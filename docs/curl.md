# curl

`curl` loads from and sends to web servers. It is a program of its own, written
in Rust, with the options and exit codes of the well-known curl. Scripts and
instructions from the internet therefore usually work. `curl --help` lists the
options.

```bash
curl -LO https://example.org/file.zip            # save under its name
curl -L -C - -o file.zip https://example.org/file.zip   # go on after a break
curl --json '{"name": "Ada"}' http://127.0.0.1:3000/api
curl -F picture=@photo.jpg https://example.org/upload
curl -s -o /dev/null -w '%{http_code}\n' https://example.org
```

## What is different

- Only HTTP/1.1 over `http` and `https`, no proxies and no files with cookies.
  An option that is missing is an error, it is never ignored in silence.
- Certificates are checked by [the same rules](certificates.md) as everywhere
  in anyOS, with the exceptions of the user. curl never opens a dialog: it says
  why and ends with 60. `-k` switches the check off for this call only and
  saves nothing.
- `-u`, `-b` and headers with secrets go only to the server that was named. After
  a redirect to another name, port or protocol they are left out.
- `-v` hides passwords and cookies.

## Structure

| Place | Content |
| --- | --- |
| `libs/libhttpwire` | addresses, heads of requests, answers piece by piece. Knows no connection, so other programs can use it |
| `bin/curl/src/options.rs` | command line |
| `bin/curl/src/connection.rs` | TCP and TLS, time limits |
| `bin/curl/src/output.rs` | files, standard output, progress |

## Tests

```bash
cd libs/libhttpwire && cargo +stable test --target x86_64-unknown-linux-gnu
python3 tests/compat/curl_server.py     # then curl_guest.sh in a VM
```

The server compares 34 results from the VM. The curl of Linux gives the same,
except that it sends cookies to another port of the same computer.
