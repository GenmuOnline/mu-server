# mu-server

A MU Online server in Rust, for the 1.02i client.

**Status:** design approved, stage 1 (the world list) in progress. `mu-login` already serves the list; what is left is trying it with the original client.

- [Documents](docs/specs/README.md) (in Spanish): design, decisions, plan and evidence.
- [AGENTS.md](AGENTS.md): rules and commands, for people and agents.

## Try it

You need [rustup](https://rustup.rs); `rust-toolchain.toml` picks the Rust version.

```sh
cargo test
```

## Run `mu-login`

```sh
cp config/mu-login.example.toml config/mu-login.toml   # set `listen` and the worlds
cargo run -p mu-login -- --config config/mu-login.toml
```

It answers the original ConnectServer: the greeting, the world list and the address of the chosen world. Type commands in the console:

| Command | What it does |
|---|---|
| `worlds` | the worlds and their state |
| `status` | connections, and how many were closed for each reason |
| `reload` | reads the file again; if it is wrong, the previous list stays and the error names the line |
| `help` | the list of commands |
| `quit` | stops the server (Ctrl+C and SIGTERM do the same) |

A new `listen`, `obfuscation`, `launcher_version` or `[limits]` needs a restart; `reload` says so. Without standard input (as a service) it keeps running.

To try it without a client, ask for the list with `printf '\xc1\x04\xf4\x02' | nc 127.0.0.1 44405 | xxd`.

`cargo build -p mu-login --no-default-features` builds it without the obfuscation layer; then `obfuscation` must be `false` in the configuration.

## Run it with Docker

```sh
cp config/mu-login.example.toml config/mu-login.toml   # the container reads the `config` folder
echo 'POSTGRES_PASSWORD=choose-one' > .env              # compose also starts PostgreSQL
docker compose up -d --build
docker compose logs mu-login
```

`docker compose attach mu-login` opens the console; Ctrl+P and then Ctrl+Q leave it with the server running. To change the worlds, edit `config/mu-login.toml` and type `reload`.
In the container, `quit` and Ctrl+C restart the server; `docker compose stop mu-login` stops it. The port in `listen` has to match the one in `compose.yaml`.
