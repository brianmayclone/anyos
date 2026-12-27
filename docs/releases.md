# Releases: Extend, Stabilize, Optimize

anyOS releases follow one pattern, **E-S-O**. Each release has one focus, and
three releases make a cycle:

| Release | Focus | What goes in |
|---|---|---|
| **E – Extend** | New things | Features, new parts of the system, more hardware, more kinds of programs |
| **S – Stabilize** | Reliability | Crashes, hangs and lost data first, then programs that install but do not work, hardware support, tests |
| **O – Optimize** | Speed | Start times, memory, disk, network and graphics, always measured before and after |

After Optimize the next cycle begins with Extend.

## What holds for every release

- **The focus decides what comes first, not what is allowed.** A small feature
  can come with a Stabilize release when it is finished and tested. Large
  rebuilds wait for the release they belong to.
- **Every release is fit for daily use.** An Extend release passes the same
  tests as the others. "Stabilize comes next" is no reason to ship a known
  crash or a loss of data.
- **Urgent corrections do not wait.** Security holes, lost data and systems
  that no longer start are corrected in a small release in between. It does not
  count in the cycle.
- **Work that is not finished stays on its branch** and moves to the next
  fitting release.
- **Speed is only claimed with a measurement**, with the conditions it was
  measured under. No optimization may remove a function.

## When a focus is done

- **Extend:** the planned features work from the user's side, are documented,
  and their gaps are written down as issues for Stabilize.
- **Stabilize:** no known crash, hang or loss of data in everyday use is open
  without a reason in the release notes. Every corrected fault has a test that
  fails without the correction.
- **Optimize:** the numbers before and after are in the release notes, and the
  full regression shows no function lost.

## Numbers and notes

The pattern does not change the version number. Its last part goes up with
every change and is never set back. The changelog and the release page name the
focus in the first line, for example "Focus: Stabilize".

## Where we are

| Release | Focus |
|---|---|
| 0.5.6640 (2026-12-27) | Optimize |
| Next release | Stabilize: reliability, hardware, compatibility of Linux, Windows, macOS and Android programs |

The pattern was decided after 0.5.6640, so the first cycle does not start with
Extend.
