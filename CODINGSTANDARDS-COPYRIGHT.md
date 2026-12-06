# Copyright Standards

> **Adopting projects:** before committing, search-and-replace the placeholder tokens `<COPYRIGHT_HOLDER>`, `<YEAR>`, and `<LICENSE>` throughout this file with your project values. Examples below show the rendered form for clarity.

## Policy

All source code files must include a license notice at the top of the file. Two forms are acceptable: (a) the **default** — a single SPDX identifier line (`// SPDX-License-Identifier: <LICENSE>`); or (b) the full two-line copyright header shown below. Use the current year for all new files that carry a full header. The header indicates ownership and licensing; absence of a header is a build-blocking lint error.

## Placeholders

| Token | Meaning | Example |
|---|---|---|
| `<COPYRIGHT_HOLDER>` | Legal owner of the code (company, individual, or organization) | `Acme Corporation` |
| `<YEAR>` | Year the file was created or last substantively modified | `2026` |
| `<LICENSE>` | License declaration the project ships under | `MIT`, `Apache-2.0`, `Proprietary` |

## Copyright Format by File Type

### C# Source Files (`.cs`)

```csharp
// Copyright (c) <YEAR> <COPYRIGHT_HOLDER>. All rights reserved.
// Licensed under the <LICENSE> license. See LICENSE file in the project root for full text.
```

### MSBuild Files (`.csproj`, `.props`, `.targets`)

```xml
<!--
  Copyright (c) <YEAR> <COPYRIGHT_HOLDER>. All rights reserved.
  Licensed under the <LICENSE> license. See LICENSE file in the project root for full text.
-->
```

### Kotlin / Java Source Files (`.kt`, `.kts`, `.java`)

```kotlin
/*
 * Copyright (c) <YEAR> <COPYRIGHT_HOLDER>. All rights reserved.
 * Licensed under the <LICENSE> license. See LICENSE file in the project root for full text.
 */
```

### Swift Source Files (`.swift`)

```swift
//
// Copyright (c) <YEAR> <COPYRIGHT_HOLDER>. All rights reserved.
// Licensed under the <LICENSE> license. See LICENSE file in the project root for full text.
//
```

### Rust Source Files (`.rs`)

Default — a single SPDX line (no other license/copyright text):

```rust
// SPDX-License-Identifier: <LICENSE>
```

Permitted alternative — the full header:

```rust
// Copyright (c) <YEAR> <COPYRIGHT_HOLDER>. All rights reserved.
// Licensed under the <LICENSE> license. See LICENSE file in the project root for full text.
```

The header precedes any crate-level inner attributes, because `#![...]` must be the first tokens in the
file.

```rust
// Copyright (c) <YEAR> <COPYRIGHT_HOLDER>. All rights reserved.
// Licensed under the <LICENSE> license. See LICENSE file in the project root for full text.

#![forbid(unsafe_code)]
```

### TypeScript / JavaScript Source Files (`.ts`, `.tsx`, `.js`, `.jsx`)

```typescript
/*
 * Copyright (c) <YEAR> <COPYRIGHT_HOLDER>. All rights reserved.
 * Licensed under the <LICENSE> license. See LICENSE file in the project root for full text.
 */
```

### Python Source Files (`.py`)

```python
# Copyright (c) <YEAR> <COPYRIGHT_HOLDER>. All rights reserved.
# Licensed under the <LICENSE> license. See LICENSE file in the project root for full text.
```

### Shell Scripts (`.sh`, `.bash`)

```bash
#!/bin/bash
#
# Copyright (c) <YEAR> <COPYRIGHT_HOLDER>. All rights reserved.
# Licensed under the <LICENSE> license. See LICENSE file in the project root for full text.
```

### Proprietary Variant (use when `<LICENSE>` is `Proprietary`)

When the project is proprietary, replace the second line with the proprietary notice. C# example:

```csharp
// Copyright (c) <YEAR> <COPYRIGHT_HOLDER>. All rights reserved.
//
// This file is proprietary and confidential. Unauthorized copying, distribution,
// or use of this file, via any medium, is strictly prohibited without the
// express written permission of <COPYRIGHT_HOLDER>.
```

## Rules

- Use the current year for newly created files. When a file is substantively rewritten, update the year.
- Place the header at the top of the file. For files with a shebang or XML/JSON declaration on line 1, the header goes on the line immediately after.
- Do **not** add headers to auto-generated files. The following are exempt:
  - `*.Designer.cs`, `*.g.cs`, `*.g.i.cs` (Roslyn / WinForms / WPF generated code)
  - Files emitted by source generators (under `obj/` or any path containing `Generated/`)
  - `bin/` and `obj/` build artifacts
  - Lockfiles: `packages.lock.json`, `package-lock.json`, `yarn.lock`, `Pipfile.lock`, `poetry.lock`, `Cargo.lock`
  - Pure data files: `*.json`, `*.yaml`, `*.toml`, `*.xml` configuration without executable code
  - Top-level `README.md`, `LICENSE`, `CHANGELOG.md`
- Do **not** modify the year on a file you only formatted, renamed, or moved without semantic change.

## Enforcement

- **CI check (recommended):** a script that fails the build when a tracked source file is missing a header. A simple grep is sufficient — match the first ~10 lines of every `.cs` (and other tracked extensions) for the literal `Copyright (c)` plus the configured holder name.
- **Pre-commit hook (recommended):** the same grep, run only against staged source files, refuses the commit when a header is missing.
- **Editor template:** configure the IDE/editor file template so newly created files start with the header pre-populated. Most editors support per-file-extension templates.
- **C# specific:** a Roslyn analyzer (e.g., a custom diagnostic, or `IDisposableAnalyzers`-style approach) can flag missing headers as a `CA`-rule warning treated as an error via `<TreatWarningsAsErrors>true</TreatWarningsAsErrors>`.

## Checklist

- [ ] Copyright header present at the top of the file
- [ ] Year reflects creation or last substantive modification
- [ ] Comment syntax matches the file type
- [ ] License declaration matches the project's actual license
- [ ] No header added to a file on the exemption list above
- [ ] Placeholder tokens (`<COPYRIGHT_HOLDER>`, `<YEAR>`, `<LICENSE>`) are replaced before commit
