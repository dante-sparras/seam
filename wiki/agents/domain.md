# Domain Docs

How the engineering skills should consume this repo's domain documentation when exploring the codebase.

## Before exploring, read these

- **`wiki/GLOSSARY.md`**, or
- **`wiki/GLOSSARY-MAP.md`** if it exists. It points at one `GLOSSARY.md` per context, kept beside that context's code. Read each one relevant to the topic.
- **`wiki/adr/`**. Read ADRs that touch the area you're about to work in. In multi-context repos, also check `src/<context>/wiki/adr/` for context-scoped decisions.

If any of these files don't exist, **proceed silently**. Don't flag their absence, and don't suggest creating them upfront. The `/domain-modeling` skill (reached via `/grill-with-docs` and `/improve-codebase-architecture`) creates them lazily when terms or decisions actually get resolved, and links each new page from `wiki/index.md`.

## File structure

Single-context repo (most repos):

```
/
├── wiki/
│   ├── index.md
│   ├── GLOSSARY.md
│   ├── adr/
│   │   ├── 0001-event-sourced-orders.md
│   │   └── 0002-postgres-for-write-model.md
│   └── agents/
└── src/
```

Multi-context repo (presence of `wiki/GLOSSARY-MAP.md`):

```
/
├── wiki/
│   ├── index.md
│   ├── GLOSSARY-MAP.md
│   ├── adr/                           ← system-wide decisions
│   └── agents/
└── src/
    ├── ordering/
    │   ├── GLOSSARY.md
    │   └── wiki/adr/                  ← context-specific decisions
    └── billing/
        ├── GLOSSARY.md
        └── wiki/adr/
```

## Use the glossary's vocabulary

When your output names a domain concept (in an issue title, a refactor proposal, a hypothesis, a test name), use the term as defined in the glossary. Don't drift to synonyms the glossary explicitly avoids.

If the concept you need isn't in the glossary yet, that's a signal that either you're inventing language the project doesn't use (reconsider) or there's a real gap (note it for `/domain-modeling`).

## Flag ADR conflicts

If your output contradicts an existing ADR, surface it explicitly rather than silently overriding:

> _Contradicts ADR-0007 (event-sourced orders), but worth reopening because…_
