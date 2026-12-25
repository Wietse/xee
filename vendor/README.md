This contains external packages not under the license of Xee.

Each directory is a copy of a W3C test-suite repository at the upstream
commit recorded below; the git blob hash of every file is upstream's. The
`filters` file in each directory is Xee's own (the tests expected to fail)
and not part of the upstream suite.

To refresh a copy, replace it with the upstream tree at a newer commit,
leave out the same files, and record the new commit here. A refresh moves
conformance verdicts by construction, so it is a change of its own.

## qt3tests (`xpath-tests/`)

This is a copy of the XPath and XQuery test suite, hosted at
https://github.com/w3c/qt3tests, at upstream commit
`201a6e466940cdfc727f4babfedcde5332b9f578` (2026-05-14).

Xee uses these tests to verify the correctness of its XPath implementation.

Some files and directories that do not contain tests have been removed in this
copy to save space:

```
drivers
releases
tools
viewer
xqueryx.zip
```

No other file was removed or changed.

## xslt30-test (`xslt-tests/`)

This is a copy of the XSLT 3.0 test suite, hosted at
https://github.com/w3c/xslt30-test, at upstream commit
`fddf1cf920087e791f13315d68dfbe874d97dc56` (2026-06-10).

Xee uses these tests to verify its XSLT implementation. The copy is
complete: no upstream file was removed or changed.
