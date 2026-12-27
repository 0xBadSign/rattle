# Run a web server in production

This page is about running a web server built with the stack: how to build it, put HTTPS in front, watch it, stop it and deploy it. To write the app itself, start with [`GUIDE.md`](GUIDE.md).

## Read this first

- **The stack is not ready to protect real data.** Almost nothing in it is proved, and `tls` and `crypto` have had no outside review (see the [stack README](README.md)).
- **This page was written by reading the code. Its commands and its Rust example were not run or compiled for this page.** Where it says that something is tested, that is what the linked README or script says. The steps have not been tried together as one setup.
- The examples use [`notes`](notes/README.md), the example app with accounts. The app of [`GUIDE.md`](GUIDE.md) is not ready for this as it is: it makes a new cookie key at each start and has no clean stop.

## Limits to plan around

These are fixed in [`server`](server/README.md), for `serve`:

| Limit | Value |
|---|---|
| Open connections | 256, then `503` |
| Request head | 16 KiB |
| Request body | 1 MiB |
| Requests on one HTTP/1.1 connection | 100 |
| Time to send a request or take a response, or to sit idle | 10 s |
| Time a handler may run | No limit |

`serve` uses one thread for each connection. For many idle connections there is `Server::serve_async` (10,000 by default), which speaks HTTP/1.1 only and no TLS. See [Many connections on a few threads](server/README.md#many-connections-on-a-few-threads).

**A panic.** Built with `rustc`, a panic in a handler gives `500` and the server goes on. Built with Rattle, [a panic aborts](../rattle/docs/REFERENCE.md#a-panic-aborts) the whole program. Return an error instead: `server::fallible` turns an `Err(Failure)` into a `500`.

## 1. Build

From the root of the repository, with `bash`, Python 3 and `rustc` 1.85 or newer:

```sh
STACK_OUT="$PWD/out" STACK_RUSTFLAGS="-C opt-level=3" stack/test.sh notes
```

This builds `notes` and the crates it uses, runs the tests of `notes` (not of the other crates), and leaves the program at `out/notes`. Keep `STACK_OUT` an absolute path, since the script changes folder.

Or build the container image of [`cloud`](cloud/README.md). It tests and builds `notes`, and the image holds only the program and an empty `/data` folder:

```sh
docker build -f stack/cloud/Containerfile -t notes .
stack/cloud/smoke.sh notes
```

`smoke.sh` needs Docker and `curl`. CI builds and tests this image on x86-64 and arm64, but not on every change to `notes`: see [`cloud`](cloud/README.md).

## 2. Settings

| Setting | For production |
|---|---|
| `NOTES_KEY` | Set it: 32 bytes or more, random and secret. Without it, everyone is signed out at each restart. Keep it in your host's secret store, never in the repository. The app takes one key, so changing it signs everyone out |
| `NOTES_DB` | A file on a disk that lasts. The image uses `/data/notes.db` |
| `NOTES_SECURE=1` | Set it when a proxy ends TLS in front of the app |
| `NOTES_CLIENT_HEADER` | The header in which your proxy puts the client's address. Read [Client addresses](#client-addresses) first |
| `PORT` | Used when no address is given on the command line. Default 8080 |

## 3. HTTPS

Put a reverse proxy that ends TLS (Caddy, nginx or your cloud's load balancer) in front of the server. Let only the proxy reach the server.

With the program, listen on this machine only:

```sh
NOTES_DB="$PWD/notes.db" NOTES_SECURE=1 ./out/notes 127.0.0.1:8080
```

Set `NOTES_KEY` in the environment first. With the image, publish the port to this machine only:

```sh
docker run -d --name notes --read-only --cap-drop ALL -v notes-data:/data \
  -p 127.0.0.1:8080:8080 -e NOTES_KEY -e NOTES_SECURE=1 notes
```

`-e NOTES_KEY` passes the value from your shell. These options come from the [`cloud` README](cloud/README.md) and `smoke.sh`; this exact command is not tested.

For Caddy, the [`server` README](server/README.md#https) gives this configuration. Caddy gets and renews the certificate by itself. This repository does not test it:

```
app.example.com {
	header Strict-Transport-Security "max-age=31536000"
	reverse_proxy 127.0.0.1:8080
}
```

### Client addresses

`notes` limits sign in and sign up to 10 tries in 10 minutes for each client ([Sign in attempts](notes/README.md#sign-in-attempts)). Behind a proxy, the app sees the proxy's address, not the client's:

- **A proxy that reaches the app from `127.0.0.1`:** this limit is off until `NOTES_CLIENT_HEADER` is set. The delay for a name and the cap on hashing still apply.
- **A proxy on another machine, or a container that sees the proxy at a network address:** all clients share one limit, so one person can use it up for everyone. This can happen with the `docker run` command above.

To fix it, make the proxy **replace** a header such as `X-Real-IP` with the client's address, then set `NOTES_CLIENT_HEADER=X-Real-IP`. The Caddy configuration above does not do this for you as written, and this repository has no setting for it: see your proxy's documentation. If the proxy does not replace the header, a client can write any address in it. Never use `X-Forwarded-For`.

### HTTPS without a proxy

`notes [ADDRESS] --tls CHAIN KEY` serves TLS 1.3 itself, from PEM files with a P-256 key (not RSA):

```sh
./out/notes 0.0.0.0:8443 --tls fullchain.pem privkey.pem
```

[`https`](https/README.md) is tested against `openssl s_client` and `curl`, but is not proved or reviewed, so **do not use this for a public server yet**. It does not reload certificates (restart after a renewal), and it does not redirect plain HTTP.

## 4. Health, logs and metrics

`notes` answers `GET /health` with `ok`. It does not check the database. `notes` writes no line for each request and has no metrics. Use your proxy's access log, or add the two crates below to your own server.

This example has a log line for each request ([`log`](log/README.md)), metrics on a second, private port ([`metrics`](metrics/README.md)), `/livez` and `/readyz`, and a clean stop. **It has not been compiled.**

```rust
use http::response::Response;
use http::router::Router;
use log::{field, Ctx, Level, Logger, Requests, Routed, Sink};
use metrics::{Health, Instrument, Registry, Shutdown};
use server::{Call, Server, Stopper};
use std::net::TcpListener;
use std::time::Duration;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let logger = Logger::new(Sink::stderr(), Level::Info);
    let requests = Requests::new(logger.clone(), |bytes: &mut [u8]| {
        // On an error the ids stay zero; the request is still answered.
        let _ = crypto::random::fill(bytes);
    });

    let registry = Registry::new();
    let instrument = Instrument::new(&registry)?;

    let hello = requests.wrap("/hello/:name", Box::new(|call: &Call, ctx: &Ctx| {
        ctx.logger.log(Level::Info, "hello", || vec![field("name", call.param("name").unwrap_or_default())]);
        Response::text(200, "hello\n")
    }) as Routed);
    let router = instrument.route(Router::new(), "GET", "/hello/:name", hello);

    let health = Health::new(); // add your own checks with `ready_check`
    let shutdown = health.shutdown();
    let router = health.routes(router); // GET /livez, GET /readyz

    let private = Router::new().route("GET", "/metrics", registry.handler());
    let metrics_listener = TcpListener::bind("127.0.0.1:9090")?;
    std::thread::spawn(move || server::serve(metrics_listener, private));

    let server = Server::new(TcpListener::bind("127.0.0.1:8080")?)?;
    let stopper = server.stopper();
    // Hand `shutdown` and `stopper` to whatever decides to stop, which calls `stop_cleanly`.
    logger.log(Level::Info, "listening", Vec::new);
    server.serve(router)?;
    Ok(())
}

fn stop_cleanly(shutdown: Shutdown, stopper: Stopper) {
    shutdown.begin(); // /readyz answers 503 from now on
    std::thread::sleep(Duration::from_secs(5)); // let the load balancer notice
    let report = stopper.stop(Duration::from_secs(10));
    eprintln!("{} connection(s) cut off", report.cut_off);
}
```

The example leaves `shutdown`, `stopper` and `stop_cleanly` unused, so `rustc` warns about them. To build it, save it as `app.rs`:

```sh
STACK_OUT="$PWD/out" stack/test.sh metrics log crypto
rustc --edition 2024 -C opt-level=3 -L out \
  --extern http=out/libhttp.rlib --extern server=out/libserver.rlib \
  --extern log=out/liblog.rlib --extern metrics=out/libmetrics.rlib \
  --extern crypto=out/libcrypto.rlib app.rs
```

To build the libraries with the optimizer too, put `STACK_RUSTFLAGS="-C opt-level=3"` before `stack/test.sh`.

- Keep `/metrics` private. If Prometheus is on another machine, bind the second port to a private address and let only Prometheus reach it.
- Requests that match no route are not logged or counted.
- Anyone who can reach `/readyz` sees the names of your checks and why they fail.
- [`middleware`](middleware/README.md) has a rate limit, cross-site request protection and security headers.

## 5. Stop and restart

**The server cannot catch `SIGTERM` or any other signal.** `Stopper::stop` works, but your program must decide when to call it, and `notes` never calls it. So a restart of `notes` can cut requests that are in progress.

In a container, `notes` is the first process, so `SIGTERM` does not end it: `docker stop` waits 10 seconds, then kills it, and the status is 137 ([`cloud`](cloud/README.md) tried this). To lose fewer requests, have your proxy or load balancer stop sending traffic first.

## 6. Data

[`db`](db/README.md), which `notes` uses, keeps the whole database in memory and in one file. Each commit writes the whole file.

- **Run one copy of `notes`.** Only one process may open the file. Copies with their own files have different data.
- **Back up the file yourself.** There is no backup command. A commit writes a new file and renames it over the old one, so on Unix a copy of the file should be a whole old or new version. Copying it while the server runs, and restoring it, are not tested.

For more than one copy, use a database server: see the [`postgres`](postgres/README.md) crate. `notes` cannot use it without code changes.

## 7. Deploy files

[`deploy`](deploy/README.md) writes files for container hosts. Build the command, then give it an app name and an image that you have pushed to a registry:

```sh
STACK_OUT="$PWD/out" stack/test.sh deploy
./out/deploy kubernetes notes ghcr.io/you/notes:1.0 /data > notes.yaml
./out/deploy cloud-run notes ghcr.io/you/notes:1.0 > service.yaml
./out/deploy fly notes ghcr.io/you/notes:1.0 > fly.toml
```

Pick one host. The command uses port 8080, the health path `/health`, 256 MB and one to three instances. To change them, edit the file, or use `App::port`, `App::health`, `App::memory_mb`, `App::instances` and `App::region` from code. If you use `/livez` and `/readyz`, note that the files use one path for every check: set each in the file by hand.

**Read the file before you apply it.** None of them sets `NOTES_KEY`, `NOTES_SECURE` or `NOTES_CLIENT_HEADER`: add these with your host's settings and secret store.

| Host | For `notes`, know this | What has run (see [`deploy`](deploy/README.md)) |
|---|---|---|
| Kubernetes | Give `/data`, or the app cannot write (the root file system is read-only). The volume is an `emptyDir`: **data is lost when the pod goes**, and an update starts with an empty database. Use a persistent volume for data you need. The service is inside the cluster only; add an Ingress or Gateway for TLS | Applied on a one-node EKS cluster; `/health` answered |
| Cloud Run | **Data is lost when an instance stops.** The file allows three instances, each with its own database: set `maxScale` to 1. Add a `serviceAccountName`. The service is private until you allow callers | Applied with changes to instances and account |
| Fly.io | The file has no volume, so data is not kept when the machine is replaced | Nothing is recorded |

Then apply it with `kubectl apply -f notes.yaml`, `gcloud run services replace service.yaml --region europe-west4` or `fly deploy`. These records are for other days and versions, not for your setup.

## 8. Test the load

[`load`](load/README.md) sends requests and reports rates, latency and failures. `load soak` runs for a long time and fails if memory or open files grow past a bound, or requests fail.

```sh
STACK_OUT="$PWD/out" STACK_RUSTFLAGS="-C opt-level=3" stack/test.sh load
./out/load http://127.0.0.1:8080/health -c 64 -d 10s
./out/load soak http://127.0.0.1:8080/health --pid PID -c 16 -r 2000 -d 8h --interval 1m --warmup 5m
```

Put the server's process id in place of `PID`. Memory and open files are measured on Linux only. `load` speaks plain HTTP, so point it at the server, not at HTTPS. `/health` does no work, so also test the routes that your users call. The longest soak in [`server/LOAD.md`](server/LOAD.md) is 30 minutes.

## Before you go live

- [ ] A proxy ends TLS and sends `Strict-Transport-Security`.
- [ ] Only the proxy can reach the server's port.
- [ ] `NOTES_KEY` is set from a secret store, and `NOTES_SECURE=1`.
- [ ] The proxy replaces the client address header, and `NOTES_CLIENT_HEADER` names it.
- [ ] The data is on a disk that lasts, one copy of the app runs, and you have restored a backup once.
- [ ] Something watches `/health` and restarts the program if it ends.
