// DESCARTABLE. Mide la arquitectura del diseño: tareas de red asíncronas + un hilo dueño del mundo + colas con tope.
use bytes::{Buf, Bytes, BytesMut};
use std::{collections::HashMap, env, sync::{Arc, Mutex, atomic::{AtomicU64, Ordering::Relaxed}}, time::{Duration, Instant}};
use tokio::{io::{AsyncReadExt, AsyncWriteExt}, net::{TcpListener, TcpSocket}, sync::mpsc};

const VIEW: i32 = 15; const CELL: i32 = 8; const OUT_QUEUE: usize = 4096;
enum Msg { Join(u16, u8, u8, u8, mpsc::Sender<Bytes>), Walk(u16, u8, u8), Leave(u16), Report(tokio::sync::oneshot::Sender<Stats>) }
#[derive(Default)] struct Stats { handled: u64, sent: u64, slow: u64, busy: Duration, worst: Duration, costs: Vec<u32> }
struct Player { map: usize, x: i32, y: i32, out: mpsc::Sender<Bytes>, pending: BytesMut }
struct Map { all: Vec<u16>, cells: Vec<Vec<u16>> }
fn cell(x: i32, y: i32) -> usize { ((y / CELL) * 32 + x / CELL) as usize }

fn world(mut rx: mpsc::Receiver<Msg>, grid: bool) {
    let mut players: HashMap<u16, Player> = HashMap::new();
    let mut maps: Vec<Map> = (0..64).map(|_| Map { all: vec![], cells: vec![vec![]; 1024] }).collect();
    let mut st = Stats::default();
    let mut slow = vec![];
    let auto = env::var("AUTO").is_ok(); let turn = Duration::from_millis(env::var("VUELTA").map_or(0, |v| v.parse().unwrap())); let mut dirty: Vec<u16> = vec![]; let mut last = Instant::now();
    let rt = tokio::runtime::Builder::new_current_thread().enable_time().build().unwrap();
    loop {
        if !dirty.is_empty() && last.elapsed() >= turn { let t = Instant::now();
            for id in dirty.drain(..) { if let Some(p) = players.get_mut(&id) { if p.out.try_send(p.pending.split().freeze()).is_err() { slow.push(id) } } }
            for id in slow.drain(..) { if players.contains_key(&id) { st.slow += 1; remove(&mut players, &mut maps, id); } }
            last = t; st.busy += t.elapsed(); st.worst = st.worst.max(t.elapsed()); }
        let m = match rx.try_recv() { Ok(m) => m, Err(mpsc::error::TryRecvError::Disconnected) => return, Err(_) if auto && !dirty.is_empty() => { last -= turn; continue } Err(_) => if dirty.is_empty() { match rx.blocking_recv() { Some(m) => m, None => return } } else {
            match rt.block_on(async { tokio::time::timeout_at((last + turn).into(), rx.recv()).await }) { Ok(Some(m)) => m, Ok(None) => return, Err(_) => continue } } };
        let t = Instant::now();
        match m {
            Msg::Join(id, map, x, y, out) => { let (x, y, map) = (x as i32, y as i32, map as usize); maps[map].all.push(id); maps[map].cells[cell(x, y)].push(id); players.insert(id, Player { map, x, y, out, pending: BytesMut::new() }); }
            Msg::Leave(id) => remove(&mut players, &mut maps, id),
            Msg::Walk(id, x, y) => {
                let (x, y) = (x as i32, y as i32);
                let Some(p) = players.get_mut(&id) else { continue };
                let (from, to, mi) = (cell(p.x, p.y), cell(x, y), p.map); p.x = x; p.y = y;
                let map = &mut maps[mi];
                if from != to { map.cells[from].retain(|&o| o != id); map.cells[to].push(id); }
                let pkt = Bytes::copy_from_slice(&[0xC1, 8, 0xD3, (id >> 8) as u8, id as u8, x as u8, y as u8, 0]);
                let mut tell = |o: u16| { let q = players.get_mut(&o).unwrap(); if (q.x - x).abs() <= VIEW && (q.y - y).abs() <= VIEW { if !turn.is_zero() { if q.pending.is_empty() { dirty.push(o) } q.pending.extend_from_slice(&pkt); st.sent += 1; return } match q.out.try_send(pkt.clone()) { Ok(()) => st.sent += 1, Err(_) => slow.push(o) } } };
                if grid { for cy in (y - VIEW).max(0) / CELL..=(y + VIEW).min(255) / CELL { for cx in (x - VIEW).max(0) / CELL..=(x + VIEW).min(255) / CELL { for &o in &maps[mi].cells[(cy * 32 + cx) as usize] { tell(o) } } } }
                else { for &o in &maps[mi].all { tell(o) } }
                st.handled += 1;
            }
            Msg::Report(tx) => { let _ = tx.send(std::mem::take(&mut st)); continue; }
        }
        for id in slow.drain(..) { if players.contains_key(&id) { st.slow += 1; remove(&mut players, &mut maps, id); } } // cola llena: afuera
        let d = t.elapsed(); st.busy += d; st.worst = st.worst.max(d); st.costs.push(d.as_nanos() as u32);
    }
}
fn remove(players: &mut HashMap<u16, Player>, maps: &mut [Map], id: u16) { if let Some(p) = players.remove(&id) { maps[p.map].all.retain(|&o| o != id); maps[p.map].cells[cell(p.x, p.y)].retain(|&o| o != id); } }

async fn serve(shards: usize, grid: bool, secs: u64) {
    let worlds: Arc<Vec<_>> = Arc::new((0..shards).map(|_| { let (tx, rx) = mpsc::channel(65536); std::thread::spawn(move || world(rx, grid)); tx }).collect());
    let sock = TcpSocket::new_v4().unwrap(); sock.set_reuseaddr(true).unwrap(); let outq = env::var("COLA").map_or(OUT_QUEUE, |v| v.parse().unwrap()); if let Ok(v) = env::var("BUF") { sock.set_send_buffer_size(v.parse().unwrap()).unwrap() } sock.bind("127.0.0.1:45901".parse().unwrap()).unwrap();
    let l: TcpListener = sock.listen(4096).unwrap();
    let writes = Arc::new(AtomicU64::new(0)); let w2 = writes.clone(); let ws = worlds.clone();
    tokio::spawn(async move { loop {
        let (s, _) = l.accept().await.unwrap(); s.set_nodelay(true).unwrap(); let (ws, writes) = (ws.clone(), w2.clone());
        tokio::spawn(async move {
            let (mut r, mut w) = s.into_split(); let (tx, mut rx) = mpsc::channel::<Bytes>(outq);
            tokio::spawn(async move { let mut batch = Vec::with_capacity(256); let mut buf = BytesMut::with_capacity(4096);
                while rx.recv_many(&mut batch, 256).await > 0 { buf.clear(); for b in batch.drain(..) { buf.extend_from_slice(&b) } writes.fetch_add(1, Relaxed); if w.write_all(&buf).await.is_err() { break } } });
            let mut buf = BytesMut::with_capacity(512); let mut shard = 0; let mut id = u16::MAX; let mut tx = Some(tx);
            'c: loop { match r.read_buf(&mut buf).await { Ok(0) | Err(_) => break, _ => {} }
                while buf.len() >= 2 { let n = buf[1] as usize; if n < 5 { break 'c } if buf.len() < n { break }
                    let m = match buf[2] { 0x03 => { shard = buf[3] as usize % ws.len(); id = (buf[6] as u16) << 8 | buf[7] as u16; let Some(tx) = tx.take() else { break 'c }; Msg::Join(id, buf[3], buf[4], buf[5], tx) } 0xD3 => Msg::Walk(id, buf[3], buf[4]), _ => break 'c };
                    buf.advance(n); if ws[shard].send(m).await.is_err() { break 'c } } }
            let _ = ws[shard].send(Msg::Leave(id)).await;
        }); } });
    let ask = async || { let mut v = vec![]; for w in worlds.iter() { let (t, r) = tokio::sync::oneshot::channel(); let _ = w.send(Msg::Report(t)).await; v.push(r.await.unwrap()); } v };
    tokio::time::sleep(Duration::from_secs(6)).await; ask().await; writes.store(0, Relaxed); let t = Instant::now();
    tokio::time::sleep(Duration::from_secs(secs)).await; let el = t.elapsed().as_secs_f64(); let v = ask().await;
    let mut c: Vec<u32> = v.iter().flat_map(|s| s.costs.iter().copied()).collect(); c.sort_unstable(); let q = |p: f64| c.get(((c.len() as f64 * p) as usize).min(c.len().saturating_sub(1))).copied().unwrap_or(0) as f64 / 1000.0;
    println!("  servidor: {:.0} pasos/s, {:.0} avisos/s en {:.0} escrituras/s | hilo del mundo ocupado {} | por paso: mitad {:.0} us, 99% {:.0} us, peor {:.1} ms | lentos echados {}",
        v.iter().map(|s| s.handled).sum::<u64>() as f64 / el, v.iter().map(|s| s.sent).sum::<u64>() as f64 / el, writes.load(Relaxed) as f64 / el, v.iter().map(|s| format!("{:.0}%", s.busy.as_secs_f64() / el * 100.0)).collect::<Vec<_>>().join(" "), q(0.5), q(0.99), v.iter().map(|s| s.worst).max().unwrap().as_secs_f64() * 1000.0, v.iter().map(|s| s.slow).sum::<u64>());
}
async fn load(n: usize, maps: usize, side: u32, stuck: usize, secs: u64) {
    let lat = Arc::new(Mutex::new(Vec::<u32>::new())); let start = Instant::now(); let mut hs = vec![];
    for i in 0..n { let lat = lat.clone(); if i % 200 == 199 { tokio::time::sleep(Duration::from_millis(20)).await }
        hs.push(tokio::spawn(async move {
            let mut seed = i as u32 * 7919 + 1; let mut rnd = move |m: u32| { seed ^= seed << 13; seed ^= seed >> 17; seed ^= seed << 5; seed % m };
            let s = TcpSocket::new_v4().unwrap(); if i < stuck { s.set_recv_buffer_size(4096).unwrap() } let s = s.connect("127.0.0.1:45901".parse().unwrap()).await.unwrap(); s.set_nodelay(true).unwrap(); let (mut r, mut w) = s.into_split();
            let base = 125 - side / 2; let (mut x, mut y) = (base + rnd(side), base + rnd(side)); let sent = Arc::new(Mutex::new(None::<(u8, u8, Instant)>)); let s2 = sent.clone();
            w.write_all(&[0xC1, 8, 3, (i % maps) as u8, x as u8, y as u8, (i >> 8) as u8, i as u8]).await.unwrap();
            if i < stuck { loop { tokio::time::sleep(Duration::from_millis(400)).await; if w.write_all(&[0xC1, 5, 0xD3, x as u8, y as u8]).await.is_err() { return } } }
            tokio::spawn(async move { let mut b = BytesMut::with_capacity(8192); loop { match r.read_buf(&mut b).await { Ok(0) | Err(_) => return, _ => {} }
                while b.len() >= 8 { let mut g = s2.lock().unwrap(); if let Some((sx, sy, t)) = *g { if b[3] == (i >> 8) as u8 && b[4] == i as u8 && b[5] == sx && b[6] == sy { if start.elapsed().as_secs() >= 6 { lat.lock().unwrap().push(t.elapsed().as_micros() as u32) } *g = None } } drop(g); b.advance(8) } } });
            tokio::time::sleep(Duration::from_millis(rnd(400) as u64)).await; let mut iv = tokio::time::interval(Duration::from_millis(400));
            loop { iv.tick().await; if start.elapsed().as_secs() > secs + 6 { return } x = (x + rnd(3)).saturating_sub(1).clamp(base, base + side - 1); y = (y + rnd(3)).saturating_sub(1).clamp(base, base + side - 1);
                *sent.lock().unwrap() = Some((x as u8, y as u8, Instant::now())); if w.write_all(&[0xC1, 5, 0xD3, x as u8, y as u8]).await.is_err() { return } }
        })); }
    for h in hs { let _ = h.await; } let mut l = lat.lock().unwrap(); l.sort_unstable(); let q = |p: f64| l[((l.len() as f64 * p) as usize).min(l.len() - 1)] as f64 / 1000.0;
    println!("  cliente: ida y vuelta, mitad {:.2} ms, 99% {:.1} ms, peor {:.1} ms ({} medidas)", q(0.5), q(0.99), q(1.0), l.len());
}
fn main() { let a: Vec<String> = env::args().collect(); let n = |i: usize| a[i].parse::<usize>().unwrap(); let rt = tokio::runtime::Runtime::new().unwrap();
    if a[1] == "s" { rt.block_on(serve(n(2), a[3] == "grilla", n(4) as u64)) } else { rt.block_on(load(n(2), n(3), n(4) as u32, n(5), n(6) as u64)) } }
