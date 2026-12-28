# Testing

| Command | What it tests | Needs |
| --- | --- | --- |
| `bash scripts/ci-tests.sh` | Parts of anyOS on the build computer. GitHub runs the same for every push. | No build of anyOS |
| `bash scripts/ci-compile.sh` | Whether the kernel and all programs, libraries and drivers compile. `ci-tests.sh` starts with it, and GitHub runs it for every push. Later runs only check what changed. | No build of anyOS |
| `bash scripts/test.sh --kunit` | The kernel, in QEMU. Builds what it needs. | QEMU |
| `bash scripts/test.sh --js` | The JavaScript engine | No build of anyOS |

Install the tools for the first one with
`bash scripts/setup_toolchain.sh --install --tests`.

## In a virtual machine

```sh
bash scripts/run.sh --kvm --std --snapshot
```

Restart QEMU after each build. It does not notice a new image.

- [Test programs and their windows](../../tests/compat/README.md)
- [Operate windows from a script](../uictl.md)
- [Check the desktop by eye](../ui-review.md)
- [Graphics](../../tests/graphics/README.md)
- [Web pages without starting anyOS](../../tools/surf-host)

## Test a program of another maker

1. Do a real task with it, not only a start.
2. Enter the result in the [compatibility list](../app-compatibility.md#updating-this-page),
   also if it failed.

## Report a result

Name the commit, the virtual machine or computer, and what you did. Say what you did not
test.
