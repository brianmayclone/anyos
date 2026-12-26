# Services

A service runs in the background, without a window.

```sh
svc list
svc status crond
svc start ftpd
svc stop ftpd
svc enable ftpd
```

`enable` starts a service with the system. The servers for files, web pages and VNC are off
after the installation.

## Write one

1. Create a [command line program](Write-a-command-line-program.md) that keeps running.
2. Add the file `sysroot/System/etc/svc/NAME`:

   ```ini
   exec=/System/bin/NAME
   args=
   depends=logd
   ```
3. Write messages with `anyos_std::log_info!` and `anyos_std::log_error!`. They appear in
   **Event Viewer**.

Other services in `depends` start first.

More: [Services](../services.md) · [Configuration with confd](../confd.md)
