# Rights of apps

The kernel tests cover which rights an app gets, the decision file and which
bundles belong to the system:

```sh
scripts/run-kunit.sh
```

`self_grant.rs` is a guest probe. Build it like any program with `anyos_std` and
put it into the bundle `Grant.app` in a home folder:

```
id=org.anyos.test.grant
name=Grant
exec=Grant
version=1.0
capabilities=all
```

Open the bundle and allow everything. The probe tries to change its own decision
by file and by system call and ends with `GRANT done failures=0`.

By hand, with an app that plays sound:

1. Open it, switch Audio off in the question: it stays silent, also when it is
   opened again, and there is no second question.
2. Allow it, then switch Audio off in Settings → Apps → Details: silent at the
   next start.
3. Set `asked=` in `/System/users/perm/UID/APP_ID` to fewer rights than the app
   declares: the question appears again. New rights are on, refused ones off.
   `APP_ID` is the ID of the app only in `/Applications` and `/System`. For a
   bundle elsewhere it is made from its path, see `kernel/src/task/app_id.rs`.
4. Copy the bundle to another folder: the copy asks again, even with the same ID.

`draw_only.rs` is a guest probe for programs that only draw. Build it the same
way as `/System/bin/draw-only` and run `draw-only` as an ordinary user. It
ends with `DRAW_ONLY done failures=0`. `draw-only free` leaves out the call:
then all lines with "refused:" fail, which shows that they test something. The
log has to contain `DENIED: gpu_video (522)` with the call and not without it.
