use std::env;
use std::fs;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::{AtomicUsize, Ordering};

const SIDE: usize = 256;
const HEADER_SIZE: usize = 3;
const FILE_SIZE: usize = HEADER_SIZE + SIDE * SIDE;
const HEX: &[u8; 16] = b"0123456789abcdef";

fn main() -> ExitCode {
    match import_terrain() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

fn import_terrain() -> Result<(), String> {
    let paths: Vec<_> = env::args_os().skip(1).map(PathBuf::from).collect();
    let [input, output] = paths.as_slice() else {
        return Err("usage: import_terrain INPUT.att OUTPUT.cells".to_owned());
    };

    convert(input, output)
}

fn convert(input: &Path, output: &Path) -> Result<(), String> {
    let original = fs::read(input).map_err(|error| format!("{}: {error}", input.display()))?;
    let cells = decode(&original).map_err(|error| format!("{}: {error}", input.display()))?;
    let (mut file, temporary) = create_temporary(output)?;
    let written = file
        .write_all(cells.as_bytes())
        .map_err(|error| format!("{}: {error}", output.display()));
    drop(file);

    let published = written.and_then(|()| publish(&temporary, output));
    let removed = fs::remove_file(&temporary)
        .map_err(|error| format!("{}: could not remove temporary file: {error}", temporary.display()));
    published.and(removed)
}

fn create_temporary(output: &Path) -> Result<(fs::File, PathBuf), String> {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let directory = output.parent().unwrap_or_else(|| Path::new("."));
    let prefix = if output
        .file_name()
        .is_some_and(|name| name.as_encoded_bytes().starts_with(b"."))
    {
        "_"
    } else {
        "."
    };
    loop {
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = format!("{prefix}mu-import-terrain-{}-{number}.part", std::process::id());
        let path = directory.join(name);
        match fs::File::create_new(&path) {
            Ok(file) => return Ok((file, path)),
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
            Err(error) => return Err(format!("{}: could not create temporary file: {error}", path.display())),
        }
    }
}

fn publish(temporary: &Path, output: &Path) -> Result<(), String> {
    fs::hard_link(temporary, output).map_err(|error| {
        if error.kind() == ErrorKind::AlreadyExists {
            format!("{}: output already exists", output.display())
        } else {
            format!("{}: {error}", output.display())
        }
    })
}

fn decode(original: &[u8]) -> Result<String, String> {
    if original.len() != FILE_SIZE {
        return Err(format!("expected {FILE_SIZE} bytes, found {}", original.len()));
    }
    if original[1..HEADER_SIZE] != [255, 255] {
        return Err("expected 256 by 256 dimensions in the header".to_owned());
    }

    let mut cells = String::with_capacity((SIDE + 1) * SIDE);
    for (y, row) in original[HEADER_SIZE..].chunks_exact(SIDE).enumerate() {
        for (x, &attribute) in row.iter().enumerate() {
            let digit = HEX
                .get(usize::from(attribute))
                .ok_or_else(|| format!("attribute {attribute} at ({x}, {y}) exceeds one hexadecimal digit"))?;
            cells.push(char::from(*digit));
        }
        cells.push('\n');
    }
    Ok(cells)
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::io;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::{FILE_SIZE, convert, decode};

    struct TestDirectory(PathBuf);

    impl TestDirectory {
        fn new() -> io::Result<Self> {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let path = std::env::temp_dir().join(format!(
                "mu-import-terrain-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&path)?;
            Ok(Self(path))
        }
    }

    impl Drop for TestDirectory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn source_bytes() -> Vec<u8> {
        let mut original = vec![0; FILE_SIZE];
        original[..3].copy_from_slice(&[1, 255, 255]);
        original
    }

    #[test]
    fn preserves_the_input_if_the_output_is_the_same_file() -> io::Result<()> {
        let directory = TestDirectory::new()?;
        let input = directory.0.join("terrain.att");
        let original = source_bytes();
        fs::write(&input, &original)?;
        let result = convert(&input, &input);
        assert!(fs::read(&input)? == original, "the importer changed the source terrain");
        let error = result.unwrap_err();
        assert!(
            error.contains("terrain.att") && error.contains("already exists"),
            "{error}"
        );
        Ok(())
    }

    #[test]
    fn preserves_the_input_if_the_output_is_a_hard_link_to_it() -> io::Result<()> {
        let directory = TestDirectory::new()?;
        let input = directory.0.join("terrain.att");
        let output = directory.0.join("alias.cells");
        let original = source_bytes();
        fs::write(&input, &original)?;
        fs::hard_link(&input, &output)?;
        let result = convert(&input, &output);
        assert!(fs::read(&input)? == original, "the importer changed the source terrain");
        let error = result.unwrap_err();
        assert!(
            error.contains("alias.cells") && error.contains("already exists"),
            "{error}"
        );
        Ok(())
    }

    #[test]
    fn preserves_an_existing_output() -> io::Result<()> {
        let directory = TestDirectory::new()?;
        let input = directory.0.join("terrain.att");
        let output = directory.0.join("terrain.cells");
        fs::write(&input, source_bytes())?;
        fs::write(&output, "existing terrain")?;
        let result = convert(&input, &output);
        assert!(
            fs::read_to_string(&output)? == "existing terrain",
            "the importer overwrote the output"
        );
        let error = result.unwrap_err();
        assert!(
            error.contains("terrain.cells") && error.contains("already exists"),
            "{error}"
        );
        assert_eq!(fs::read_dir(&directory.0)?.count(), 2);
        Ok(())
    }

    #[test]
    fn writes_a_new_output() -> io::Result<()> {
        let directory = TestDirectory::new()?;
        let input = directory.0.join("terrain.att");
        let output = directory
            .0
            .join(format!(".mu-import-terrain-{}-0.part", std::process::id()));
        fs::write(&input, source_bytes())?;
        convert(&input, &output).unwrap();
        assert_eq!(fs::read_dir(&directory.0)?.count(), 2);
        assert_eq!(
            fs::read_to_string(&output)?,
            format!("{}\n", "0".repeat(256)).repeat(256)
        );
        Ok(())
    }

    #[test]
    fn keeps_all_four_attribute_bits_in_row_order() {
        let mut original = vec![0; 65_539];
        original[..3].copy_from_slice(&[1, 255, 255]);
        original[3..19].copy_from_slice(&[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15]);
        original[259] = 1;
        let cells = decode(&original).unwrap();
        let rows: Vec<_> = cells.lines().collect();
        assert_eq!(rows.len(), 256);
        assert!(rows.iter().all(|row| row.len() == 256));
        assert!(rows[0].starts_with("0123456789abcdef"));
        assert!(rows[1].starts_with('1'));
    }

    #[test]
    fn rejects_the_wrong_size() {
        assert!(decode(&[0, 255, 255]).unwrap_err().contains("65539"));
    }

    #[test]
    fn rejects_the_wrong_dimensions() {
        let original = vec![0; 65_539];
        assert!(decode(&original).unwrap_err().contains("256 by 256"));
    }

    #[test]
    fn rejects_an_attribute_that_does_not_fit_one_digit() {
        let mut original = vec![0; 65_539];
        original[..3].copy_from_slice(&[1, 255, 255]);
        original[260] = 16;
        assert!(decode(&original).unwrap_err().contains("(1, 1)"));
    }
}
