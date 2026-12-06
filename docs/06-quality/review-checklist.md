Status: Valid | Updated: 2026-12-05

# Review checklist

- [ ] No new `unsafe` block without `// SAFETY:`
- [ ] New write path → `restore()` + test present
- [ ] Hardware logic: source (LHM file/commit) in the header
- [ ] No panics in the service path
- [ ] Errors are passed on with context, not swallowed
- [ ] Doc comments for public API
- [ ] Hardware matrix / requirements updated, if affected
- [ ] Source code English throughout: identifiers, comments, doc comments, test names, error messages, log output
- [ ] Docs and the decision register in English (British spelling); user-visible texts in German
- [ ] Evidence rule (ADR-0054):
  - New or changed statements about system behaviour name their citation or begin with **Planned:**.
  - Changed code that the docs point to has been followed up there.
