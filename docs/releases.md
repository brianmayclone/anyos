# Releases: Extend, Stabilize, Optimize

anyOS releases normally follow one pattern, **E-S-O**. Each release has one focus, and
three releases make a cycle:

| Release | Focus | What goes in |
|---|---|---|
| **E – Extend** | New things | Features, new parts of the system, more hardware, more kinds of programs |
| **S – Stabilize** | Reliability | Crashes, hangs and lost data first, then programs that install but do not work, hardware support, tests |
| **O – Optimize** | Speed | Start times, memory, disk, network and graphics, always measured before and after |

After Optimize the next cycle begins with Extend.

## The combined release after 0.6.8798

Version 0.6.9171 combined **Stabilize and Optimize**, including drivers. Both
sets of completion criteria below applied, with speed measured by the
[performance comparison plan](performance.md). The next cycle starts with
**Extend**.

## Stable and Testing

There are two kinds of downloads:

| | **Stable** | **Testing** |
|---|---|---|
| For whom | Everyone | People who want to try a correction or a new feature early, on a computer without important data |
| Contents | A completed release focus or the combined step above | The state between two steps, for example support for a certain notebook |
| Tests | All, including a new installation and an update | The kernel's own tests and a start of the installer. The notes say what else was tested and what was not |
| On GitHub | Marked **Latest** | Marked **Pre-release**, with *Testing* in the title |
| System Update | Offers it | Never offers it. From a Testing version it leads to the next Stable one, because that has a higher number |

With Testing the pattern reads **T-E-S-O**. Testing is not a fourth step. A
Testing release can come before any of the three, as often as it helps, and
does not count in the cycle. It has the same kind of number as every version,
so nobody has to guess which one is newer.

A Testing release never contains a fault that is known to lose data. If one is
found afterwards, the release is withdrawn or its notes say so in the first
line.

## What holds for every release

- **The focus decides what comes first, not what is allowed.** A small feature
  can come with a Stabilize release when it is finished and tested. Large
  rebuilds wait for the release they belong to.
- **Every Stable release is fit for daily use.** An Extend release passes the same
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
| 0.5.6893 (2026-12-27) | Stabilize |
| 0.5.6915 (2026-12-27) | Corrections, outside of the cycle |
| 0.5.7339 (2026-12-28) | Extend |
| 0.5.7570 (2026-12-28) | Stabilize |
| 0.6.7867 (2026-12-28) | Optimize |
| 0.6.8798 (2026-12-29) | Extend |
| 0.6.9171 (2026-12-29) | Stabilize and Optimize |
| 0.6.10009 (2026-12-30) | Extend |
| 0.7.10701 (2026-12-31) | Stabilize |
| 0.7.12302 (2027-01-02) | Extend |
| 0.7.12626 (2027-01-02) | Stabilize |
| Next Stable | Optimize |

Test results that name 0.6.9436 come from an internal build of the same day. It was not
published, 0.6.10009 replaced it.

The pattern was decided after 0.5.6640, so the first cycle does not start with
Extend.
