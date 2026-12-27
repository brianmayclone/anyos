# Contributing

Everybody is welcome. You can also help without writing code: report problems, try
programs, correct a guide.

## A change, step by step

1. [Search the issues](https://github.com/brianmayclone/anyos/issues). Open one if there is
   none, so that nobody does the work twice.
2. Fork the project and create a branch.
3. Keep the change small and on one topic. Format Rust code with `rustfmt`.
4. [Test it](Testing.md).
5. Name the issue in the commit, for example `Refs #123`.
6. Open a pull request. Describe the change and what you tested. Add a picture if
   something visible changes.

## Rules

- No passwords, private data or private paths in code, issues or pictures.
- No programs, fonts or drivers of others without a license that allows it. Name their
  source and license.
- Every area gets its own source file.
- What several programs can use belongs into `libs`.
- Update the guide in `docs` together with the code. Changes that users notice go into
  the [changelog](../../CHANGELOG.md) under "Next version".

## Change this wiki

Do not edit the pages here on GitHub. The next publication would overwrite them. Their
sources are in [`docs/wiki`](../wiki).

```sh
python3 scripts/build_wiki.py --check
python3 tests/build_wiki.py
```

Write relative links, such as `First-steps.md` or `../dock.md`. A new page also needs a
line in `_Sidebar.md`.

When the change is on `main`, the workflow
[Wiki](https://github.com/brianmayclone/anyos/actions/workflows/wiki.yml) publishes it
within a few minutes. To look at the pages before, write them into a folder:

```sh
python3 scripts/build_wiki.py build/wiki
```

## Releases

Releases follow the pattern **Extend, Stabilize, Optimize**: one release brings new
features, the next makes them reliable, the third makes them fast. Corrections of security
holes and lost data do not wait for their turn. Testing releases
come in between and are marked as pre-releases. See [Releases](../releases.md).

Maintainers prepare a release with the workflow *anyOS Release* and sign it on their own
computer. See [Building and verification](../system-updates.md#building-and-verification).
