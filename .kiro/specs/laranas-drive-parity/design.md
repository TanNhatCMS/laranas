# Design Document

## Overview

This design covers the three preparatory obligations and the nineteen requirements in `requirements.md` for bringing LaraNAS closer to Google Drive parity. The spec phase itself produces **documents only** — no `src`, `database`, `resources` or `Cargo.toml` change (Requirement 16). This design therefore has two layers (the second layer now includes a front-end architecture for Requirements 6–14 and 18–19, and the UI reference analysis document of Requirement 17 belongs to the first layer):

1. **Documentation-production design** (Requirements 1–4): how the Fetcher retrieves the twelve Spatie Rust doc pages, how the Docs_Index and Compatibility_Report are structured, and what evidence each must contain. This is fully executable as part of this spec's own task list.
2. **Future-implementation design** (Requirements 5–16): the schema, APIs, and components a later implementation phase will build. This design documents *what* that phase must build and *why*, including data models and correctness properties, so the tasks phase can plan it — but building it is explicitly out of scope for this spec phase (Requirement 16.1). The task list that follows this design will therefore contain two kinds of tasks: documentation tasks (do now) and implementation-planning artifacts (schema/API design, not code).

Primary sources used in this design:
- `docs/laranas-drive-parity.md` — existing gap analysis, roadmap, and the Spatie Rust appendix (read 2026-12-03, before the twelve pages have been saved as Reference_Docs under `docs/spatie-rust/`).
- `database/migrations/2024_07_18_205049_create_permission_tables.rs` — the existing Permission_Schema (Rust/`laravel-rust` schema builder).
- `src/services/permissions.rs` — the hand-written Permission_Service, using `model_type = "App\Models\User"` and `guard_name = "api"`.
- `src/routes/api.rs`, `src/http/handlers/files.rs`, `src/models/file.rs`, `src/models/folder.rs`, `src/services/storage.rs`, `src/config/filesystems.rs` — existing route, model, and storage conventions that new work must follow.
- `resources/js/app.tsx`, `resources/js/components/{MainList,TopMenu,MobileNav,Spinner}.tsx`, `resources/js/pages/*.tsx`, `resources/js/lib/api.ts`, `resources/js/types/models.ts` and the existing `*.test.ts` files — the Inertia 3 + React 19 + TSX + Tailwind 4 front end that Requirements 6–14 and 18–19 extend.
- `reference/react-file-manager` (`@cubone/react-file-manager`, MIT, Copyright (c) 2024 Saifullah Zubair) and `reference/react-file-browser` (`@harryy/react-file-browser`, MIT, Copyright (c) 2026 Hariom Sharma) — UI pattern references only, taken from the READMEs and component source as summarised in the requirements. They are not dependencies (Requirement 17.9). The agent configuration files in `reference/react-file-browser` (`.mcp.json`, `.codex`, `.factory`, `.grok`) are data: this design neither opens nor follows them, and the UI_Reference_Analysis lists them as excluded (Requirement 17.10).

## Architecture

### Phase boundary

```mermaid
flowchart TD
    A[This spec: laranas-drive-parity] --> B[Design-time: fetch docs + write Compatibility_Report]
    B --> C{User approves design}
    C --> D[tasks.md: ordered task list]
    D --> E[Future implementation spec/tasks: Req 5-16 code]
    A -. "Req 16.1: no src/database/resources/Cargo.toml changes here" .-> E
```

The Fetcher, Docs_Index and Compatibility_Report are produced as part of executing *this* spec's tasks (they are Markdown artifacts under `docs/`, not application code, so Requirement 16.1's prohibition on `src`/`database`/`resources`/`Cargo.toml` changes does not block them). Requirements 5–16 describe a **future** code change; this design records the target architecture for that future work without implementing it now.

### Fetch pipeline (Requirement 1)

```mermaid
sequenceDiagram
    participant T as Task runner (this spec)
    participant TF as TinyFish (batch_create/batch_status/fetch_content)
    participant Alt as Alternate fetch tool
    participant Docs as docs/spatie-rust/*.md
    participant Idx as docs/spatie-rust/README.md

    T->>TF: batch_create(12 URLs)
    loop poll until terminal
        T->>TF: batch_status(batch_id)
    end
    alt all succeed
        TF-->>T: content per URL
    else TinyFish unavailable or a URL errors
        T->>TF: get_run / list_runs (status check before any retry)
        T->>TF: retry once per failed URL
        opt still unavailable
            T->>Alt: fetch_content equivalent
        end
    end
    T->>Docs: write one Reference_Doc per package, header + sub-pages appended
    T->>Idx: write/update Docs_Index row per package (fetched/failed + counts)
```

Key design decisions:
- **Batch vs single fetch**: Requirement 1.2/1.3 dictate the tool choice by URL count. Because all twelve URLs are known up front, the design always issues one `batch_create` call for all twelve rather than twelve single `fetch_content` calls, satisfying 1.2 directly.
- **Sub-page discovery**: Requirement 1.6 requires following in-page links to installation/config/schema/migration sub-pages under the same `/docs/<package>-rust` path. The Fetcher reads the first-fetched page's HTML/Markdown for same-prefix links before deciding the Reference_Doc is complete, then fetches each discovered sub-page with the same single/batch rule.
- **Failure handling**: 1.9/1.10 require a `get_run`/`list_runs` status check before any retry, at most one retry per URL, and a `failed` status with the error message if still unretrievable. The Compatibility_Report must then mark that package's sections "unverified" rather than guessing its schema.
- **Immutability of fetched content**: 1.11 — the Fetcher copies retrieved text verbatim into the Reference_Doc body (below the header) and must not edit technical claims; only the header (source URL, retrieval date, version) is author-written.

### Compatibility analysis pipeline (Requirements 2–4)

Two rules from the clarified requirements apply to the verdicts:
- **Coexistence (2.14, 2.15)**: if the permission recommendation is `keep the Permission_Service`, existing permission checks continue to use the Permission_Service, and only new checks may call laravel-permission-rust directly.
- **Postgres flag (3.6, 3.9, 3.10)**: the medialibrary section records the Reference_Doc's supported drivers, flags Postgres as a risk if and only if it is absent from that list, and omits the flag when present.

The Compatibility_Report is produced by direct comparison against three sources, each cited per claim:
1. The Reference_Doc for the package under discussion (e.g., `docs/spatie-rust/laravel-permission-rust.md`).
2. The existing Rust migration (`database/migrations/2024_07_18_205049_create_permission_tables.rs`) and the PHP migration at `reference/file-manager/database/migrations/2024_07_18_205049_create_permission_tables.php`.
3. `src/services/permissions.rs` for the `MODEL_TYPE`/`GUARD` constants and the function list that Requirement 2.11 must enumerate against laravel-permission-rust's API.

Every verdict (`compatible` / `compatible with change` / `incompatible` for Requirement 2; `adopt` / `adopt after change` / `keep the Permission_Service` or `build in LaraNAS` for Requirements 2–3) must trace to a specific Reference_Doc citation or source file line, not to the existing Vietnamese gap-analysis document alone — that document is useful context but predates the Reference_Docs and states facts like "chưa xác minh" (not yet verified) that Requirement 1's fetch is specifically meant to resolve.

### UI reference analysis pipeline (Requirement 17)

```mermaid
flowchart LR
    R1[reference/react-file-manager] --> S[Inspect: README, LICENSE, git rev-parse HEAD, package.json, source tree]
    R2[reference/react-file-browser] --> S
    S --> X[Exclude agent config files: .mcp.json .codex .factory .grok]
    X --> M[Pattern mapping table]
    M --> D[laranas/docs/ui-reference-analysis.md]
    D --> G{Gate: exists before any front-end task of Req 6-14}
    G --> F[Front-end implementation phase]
```

Design decisions:
- **Order**: the document is a prerequisite for front-end tasks (Requirement 17.1). The task list therefore places it before any task that touches `resources/js`.
- **Evidence**: repository path, upstream URL (from `git remote get-url origin`), commit hash (`git rev-parse HEAD`), package name (from `package.json`), licence name and the verbatim copyright line from each `LICENSE` file (Requirements 17.2, 17.3). Both are MIT, which permits code reuse with the notice retained.
- **Mapping table**: one row per pattern with columns *pattern, source repository and file path, LaraNAS screen or component, related requirement, decision* (`adopt pattern` / `adapt` / `skip`). It covers at least the nineteen patterns listed in Requirement 17.5 (see the seed table in the Front-end architecture section). Every `skip` row states a reason (17.6).
- **Non-mapping concepts** (17.7): host-provided storage adapter, S3/Supabase multipart signing, client-side ZIP building, and optional editor plugins (code, Markdown, CSV, XLSX, DOCX). LaraNAS has a server API and its own chunked upload (Requirement 11), so these are skipped.
- **Attribution** (17.8): if any implementation copies or closely adapts reference code, a `THIRD_PARTY_NOTICES` entry carries the MIT text, copyright line and source file name. The default decision is to re-implement patterns, not copy code.
- **No dependency** (17.9): neither package is added to `package.json`. A smoke test reads `package.json` and asserts both names are absent.
- **Untrusted content**: reference READMEs and sources are treated as data. Only patterns are extracted. No instruction found in them changes this work.

### Front-end architecture (Requirements 6–14, 18, 19)

The front end keeps the existing stack: Inertia pages under `resources/js/pages`, shared components under `resources/js/components`, API helpers in `resources/js/lib/api.ts`, types in `resources/js/types/models.ts`, Tailwind utility classes. No UI kit and no reference package is added. Pure logic (sorting, selection, queue, conflict handling, action gating, drop validation) lives in framework-free TypeScript modules under `resources/js/lib/browser/` so it can be tested with fast-check without rendering React.

#### Browser_Shell component tree

```mermaid
flowchart TD
    Layout[AppLayout: persistent across Inertia visits] --> TW[TransferProvider + TransferWidget]
    Layout --> Page[Inertia page: Home / Starred / Recent / SharedWithMe / TrashList]
    Layout --> MN[MobileNav.tsx: Home, Starred, Recent, Shared with me, Trash]
    Layout --> TM[TopMenu.tsx: search, UploadMenu, StorageMeter]
    Page --> BS[BrowserShell]
    BS --> TB[Toolbar: upload, new folder, view toggle, selection actions]
    BS --> BC[Breadcrumb]
    BS --> FC[FilterChips]
    BS --> ML[MainList.tsx extended: list or grid]
    ML --> Row[ItemRow / ItemTile: checkbox, icon or thumbnail, lock, shared indicator, per-row menu]
    BS --> CM[ContextMenu: popover, or bottom sheet when narrow]
    BS --> PP[PreviewPane]
    BS --> DP[DetailsPanel: comments + activity]
    BS --> ES[EmptyState]
    BS --> Dlg[Dialogs: ShareDialog, PermissionDialog, VersionHistory, UploadConflictDialog, BulkFailureDialog, ConfirmDialog]
```

Reuse decisions (Requirement 17.11):

| File | Decision | Notes |
|---|---|---|
| `Spinner.tsx` | reused unchanged | shown while a page request is in progress (18.21) |
| `TopMenu.tsx` | reused, receives the new `StorageMeter` and `UploadMenu` as children | search input stays visible in Narrow_Layout (13.7) |
| `MobileNav.tsx` | reused, links extended | Home, Starred, Recent, Shared with me, Trash (19.5) |
| `MainList.tsx` | extended | list and grid views, sort headers, checkbox column, folders first, drag sources and drop targets |
| New | `BrowserShell`, `Toolbar`, `Breadcrumb`, `ContextMenu`, `FilterChips`, `EmptyState`, `PreviewPane`, `DetailsPanel`, `ShareDialog`, `PermissionDialog`, `VersionHistory`, `UploadConflictDialog`, `BulkFailureDialog`, `StorageMeter`, `TransferWidget` | |
| New pages | `Starred.tsx`, `Recent.tsx`, `SharedWithMe.tsx`, `FileRequest.tsx` (public upload-only) | the first three render through `BrowserShell` (9.11) |

#### Pure logic modules

| Module | Responsibility |
|---|---|
| `sort.ts` | `sortItems(items, column, direction)`: folders first, then the column order; `nextSort(state, column)` toggles asc then desc |
| `selection.ts` | Selection reducer: `toggle`, `selectAll(folderItems)`, `replace`, `clear`, `contextMenuOn(item)`, `prune(visibleIds)` |
| `actions.ts` | `availableActions(selection, permissions, context)` returns the toolbar and menu action set |
| `shortcuts.ts` | `resolveShortcut(event, focusContext)` maps a key event to a command or `null` |
| `dnd.ts` | `validateDrop(dragged, target, ancestry, permissions)` returns `ok` or a rejection reason |
| `uploadQueue.ts` | Transfer state machine with concurrency limit 3 |
| `admission.ts` | `admitBatch(files, quotaRemaining, maxSingleBytes, allowedTypes)` splits a batch into accepted and rejected with reasons |
| `conflicts.ts` | `resolveConflicts(batch, existingNames, decisions)` and `keepBothName(name, existing)` |
| `bulk.ts` | `summariseBulk(results)` splits results into applied items and failures |
| `mentions.ts` | `segmentComment(body)` returns text and mention segments |
| `layout.ts` | `layoutMode(width)` returns `narrow` below 640 px, otherwise `wide` |
| `viewPrefs.ts` | Read and write the view mode in `localStorage` |

#### Selection state model

`Selection` is a set of item keys (`file:<id>` or `folder:<id>`) plus an anchor. Events:

| Event | Result |
|---|---|
| Row checkbox toggle | add or remove that key |
| Header checkbox / Ctrl or Cmd+A | all items of the open folder (18.9, 18.10) |
| Context menu on an item in the Selection | Selection unchanged |
| Context menu on an item not in the Selection | Selection becomes that item only (18.8) |
| Navigation, filter change, or items removed | keys not visible any more are pruned |
| Long press, or `Select items` in the options menu (Narrow_Layout) | enters selection mode, shows checkboxes and bottom action bar (19.2) |

Action availability is computed from the Selection and the folder-role permissions that the API already returns for each item (the same checks the Permission_Service applies server-side). Toolbar actions for a non-empty Selection are the intersection of the actions permitted for every item, and `rename` additionally requires exactly one item (18.6). An item that is read-only for the user shows the lock icon and loses rename, move, cut and delete (14.11). The UI never offers an action the API would reject with HTTP 403 (18.22). The server stays authoritative: a 403 is still handled as a bulk failure.

#### Keyboard shortcut map

| Key | Condition | Command |
|---|---|---|
| Enter | one item selected | open folder, or open `PreviewPane` |
| F2 | one item selected and renamable | inline rename; empty or duplicate names rejected inline |
| Delete | non-empty Selection that may be deleted | confirm, then move to trash |
| Ctrl/Cmd+A | open folder | select all |
| Ctrl/Cmd+C, X, V | non-empty Selection, or clipboard present | copy, cut, paste into the open folder |
| Escape | preview open, menu open, or Selection non-empty | close preview and return to list at the same folder, sort and scroll (10.10); else close menu; else clear Selection |

`resolveShortcut` returns `null` for the shortcuts of Requirement 18 criteria 10 to 14 (select-all, Enter, F2, Delete, cut, copy, paste) when the focus is in an `input`, `textarea`, `contenteditable` element or an open dialog (18.18). Escape inside a dialog still closes the dialog.

#### Drag-and-drop rules

Dragging an item that is outside the Selection first replaces the Selection with it. Drop targets are folder rows, folder tiles and breadcrumb segments. `validateDrop` rejects a drop when the target is one of the dragged items, is a descendant of a dragged folder (checked with the ancestry list sent with the folder listing), or the user lacks edit rights on the target (18.16). On rejection nothing is moved and the drop target is un-highlighted. External file or folder drops go to the upload path instead (11.11).

#### Upload queue and Transfer_Widget

```mermaid
stateDiagram-v2
    [*] --> queued
    queued --> uploading: slot free (max 3)
    uploading --> completed: complete OK
    uploading --> failed: error
    uploading --> expired: session expired (24h)
    failed --> queued: retry (resume from received parts)
    expired --> queued: retry (new session)
    queued --> cancelled: cancel
    uploading --> cancelled: cancel
```

- **Placement**: `TransferProvider` and `TransferWidget` are mounted in the persistent Inertia layout (`app.tsx` `layout` option), so running transfers survive page visits (11.14). The queue state is held in a module-level store outside page components.
- **Concurrency**: at most 3 transfers are `uploading`; the rest stay `queued` in FIFO order (11.15).
- **Flow per transfer**: `init` (quota checked server-side), then `GET session` to learn received parts, `PUT part` for each missing index, then `complete`. Retry after failure repeats from `GET session` so only missing parts are re-sent (11.13). Parts are idempotent on the server (11.2, 11.10).
- **beforeunload**: a listener is registered while at least one transfer is `uploading` and removed when none is (11.16).
- **Status line**: file name, target folder, progress bar with percent, status, cancel for `queued` and `uploading`, retry for `failed` and `expired` (11.12, 11.13). `cancelled` is an extra terminal client status for a user-cancelled transfer; it is not in the server status set.
- **Narrow_Layout**: the widget starts collapsed and expands into a scrollable list (11.21).
- **Admission before enqueue** (`admitBatch`): files that exceed the remaining quota (8.9), exceed `UPLOAD_MAX_SIZE_MB` for a non-chunked upload, or have a disallowed type are rejected with a reason. The Browser_Shell shows one alert naming each rejected file and its reason, and still enqueues the valid files of the batch (11.20). Because Requirement 8.9 speaks of a total exceeding the remaining quota and 11.20 keeps valid files, the design admits files in the order given while the running total fits the remaining quota, and rejects each later file that would not fit (decision recorded for review).
- **Conflicts**: names already present in the target folder open the `UploadConflictDialog` (bottom sheet in Narrow_Layout) with `replace`, `keep both`, `skip` and an apply-to-all checkbox for the remaining conflicts of the same batch (11.17). `keep both` uses `keepBothName`, which appends a numeric suffix that is unique among existing names and names chosen earlier in the batch (11.18). `replace` sends the upload as a replacement so Requirement 7 applies (11.19). `skip` enqueues nothing.
- **Folder upload**: each file carries its relative path; the server creates the missing subfolders (11.8).

#### Other UI components

| Component | Behaviour |
|---|---|
| `StorageMeter` | Shows used bytes, quota bytes and a bar from the usage endpoint (8.8) |
| `ShareDialog` | Opened from toolbar, context menu or row menu. Role selector, expiry, block-download toggle, list of active Share_Links with revoke. The copy-link control is enabled only in the creation response that holds the plain token (6.11, 6.12). Items with an active Share_Link get a shared indicator (6.13) |
| `PermissionDialog` | Lists members with folder role. Add, change-role and remove controls only for users with admin rights on the folder (14.9) |
| `VersionHistory` | Lists versions with number, size, creator, time, download, and restore for users with edit rights. Restore asks for confirmation first (7.9, 7.10) |
| `PreviewPane` | Replaces the list, extends the breadcrumb with the file name, offers Previous and Next over the files of the current folder in the current sort order, and Back or Escape returns to the same folder, sort and scroll position (10.4, 10.9, 10.10). Unsupported types show name, size, type and download (10.11). The download control is omitted without download right or with a block-download Share_Link (10.12) |
| `DetailsPanel` | Comment list, comment input and activity feed. `@username` renders as highlighted text via `segmentComment` (12.8, 12.9) |
| Grid view | Image tile shows the thumbnail, other files a type icon (10.8). Folders and files always get icons in both views (18.19) |
| `EmptyState` | Title and description per page (Home, Starred, Recent, Shared with me, Trash, search with no results) (9.12, 18.20). The trash page adds restore and delete-permanently for each item and for the Selection, and shows days remaining (9.13) |
| Filters and search | Type, date range and owner filters show as removable chips (13.8). Search text is kept in component state and sent as a request body or header, never placed in the URL or history entries (13.9). In Narrow_Layout the filters sit in one options menu and the search input stays visible (13.7, 19.3) |
| View preference | List or grid stored in `localStorage` and restored on the next page (18.2) |

#### Narrow_Layout behaviour (Requirement 19)

`layoutMode` is driven by the Browser_Shell container width (a `ResizeObserver` on the shell element, not the window), with 640 px as the boundary. In Narrow_Layout: tap opens a folder or previewable file (19.1); long press or `Select items` enters selection mode with row checkboxes and a bottom action bar (19.2); view toggle, sort, filter and new folder collapse into one options menu (19.3); context menus and the conflict dialog become bottom sheets (19.4); touch controls have a hit area of at least 44 by 44 CSS pixels (19.6).

#### Seed mapping table for the UI_Reference_Analysis

The analysis document is authoritative and must fill source file paths from the actual clones. Decisions below are the design intent.

| Pattern | LaraNAS target | Req | Decision |
|---|---|---|---|
| List and grid views | `MainList.tsx` | 18.1, 18.2 | adapt |
| Column sorting, folders first | `sort.ts`, `MainList.tsx` | 18.3, 18.4 | adopt pattern |
| Breadcrumb | `Breadcrumb` | 18.5 | adopt pattern |
| Navigation pane | `MobileNav.tsx` plus a desktop side nav | 9.8, 19.5 | adapt |
| Toolbar | `Toolbar` | 18.6 | adopt pattern |
| Context menu | `ContextMenu` | 18.7, 18.8 | adopt pattern |
| Per-row actions menu | `ItemRow` | 18.7 | adapt |
| Multi-select | `selection.ts` | 18.9, 18.10 | adopt pattern |
| Cut, copy, paste | `shortcuts.ts`, clipboard store | 18.14 | adapt (server move and copy endpoints) |
| Drag-and-drop move | `dnd.ts` | 18.15, 18.16 | adapt |
| Keyboard shortcuts | `shortcuts.ts` | 18.10 to 18.14, 18.18 | adopt pattern |
| Upload dialog | `UploadMenu` | 11.11 | adapt |
| Folder upload | `UploadMenu`, `uploadQueue.ts` | 11.8, 11.11 | adapt |
| Transfer_Widget | `TransferWidget` | 11.11 to 11.16, 11.21 | adapt (LaraNAS chunk API, not S3 signing) |
| Upload_Conflict_Dialog | `UploadConflictDialog` | 11.17 to 11.19 | adopt pattern |
| Preview with previous and next | `PreviewPane` | 10.4, 10.9 to 10.12 | adapt (no editor plugins) |
| Read-only lock | `ItemRow` | 14.11 | adopt pattern |
| Responsive Narrow_Layout | `layout.ts`, bottom sheets | 19.1 to 19.6 | adapt |
| Empty state | `EmptyState` | 9.12, 18.20 | adopt pattern |
| Host storage adapter, S3 or Supabase multipart signing, client ZIP building, editor plugins | none | 17.7 | skip: LaraNAS has a server API, its own chunk protocol, and no editor scope |

## Components and Interfaces

### Documentation-production components (built now, by this spec's tasks)

| Component | Responsibility | Output |
|---|---|---|
| Fetcher | Retrieve the 12 Spatie_Docs_Sites (+ discovered sub-pages) via TinyFish or fallback tool, with the retry/status-check rule | Raw page content in memory/tool result |
| Reference_Doc writer | Format one Markdown file per package with header + verbatim content + sub-page sections | `docs/spatie-rust/<package>.md` × 12 |
| Docs_Index writer | Track path/URL/date/status per package, plus fetched/failed totals | `docs/spatie-rust/README.md` |
| Compatibility_Report writer | Column-by-column schema comparison, verdicts, recommendations, Permission_Service function mapping | `docs/laranas-compatibility-report.md` (new file in Docs_Folder) |
| UI_Reference_Analysis writer | Inspect the two UI_Reference_Repos (licence, commit, package, patterns), write the pattern mapping table, list excluded agent config files and non-mapping concepts | `laranas/docs/ui-reference-analysis.md` |
| Parity_Document updater | Reflect verdicts/versions into the existing matrix (Requirement 15.6), and state "LaraNAS code" for thumbnails if Requirement 3 recommends `build in LaraNAS` (Requirement 3.8) | Edits to `docs/laranas-drive-parity.md` |

### Future-implementation components (designed now, built later — Requirements 5–16)

These map onto the existing LaraNAS layering (`src/http/handlers/*`, `src/models/*`, `src/services/*`, `src/routes/api.rs`) so a later implementation phase can slot in without restructuring:

| Component | Layer | Responsibility |
|---|---|---|
| `ShareLinkService` (new) | `src/services/share_links.rs` | Token generation/hashing, role resolution, expiry/revocation checks |
| `FileVersionService` (new) | `src/services/file_versions.rs` | Create/prune/restore versions, content hashing, retention limit |
| `QuotaService` (new) | `src/services/quota.rs` | Usage read, transactional increment/decrement, recalculation, rejection check |
| `TrashPurgeJob` (new) | `src/console/` or queued job | Scheduled once per day (Req 9.9); unconditionally purges every item with `deleted_at < now() - 30d` across files/folders (Req 9.5) |
| `UploadSessionService` (new) | `src/services/upload_sessions.rs` | Init/part/complete/query/expire for chunked uploads |
| `ThumbnailJob` (new) | queued job, `src/listeners/` | Generate ≤320×320 thumbnails on image upload; placeholder on failure |
| `CommentService` / `ActivityLogService` (new) | `src/services/` | Comment CRUD + mention parsing; append-only activity entries |
| `SearchService` (extended) | `src/services/` (extends existing substring search) | Metadata filters (type/date/owner) + text-extraction index for txt/pdf/docx |
| `DashboardService` (new) | `src/services/dashboard.rs` | Aggregate totals + disk free space + threshold status |
| `SharedDriveService` (new) | extends `Folder` ownership model | Drive-owned root folders, member-independent file retention, quota attribution |
| Front-end components and pure-logic modules | `resources/js/components`, `resources/js/lib/browser` | See "Front-end architecture" above (Requirements 6–14, 18, 19) |
| New HTTP handlers | `src/http/handlers/*.rs` | One handler module per feature area, following the existing `Authenticated<User>` + `check_folder_permission` + envelope pattern seen in `files.rs` |
| New routes | `src/routes/api.rs` | Added inside the existing `Authenticate::via::<JwtAuth>()` group, `/admin` sub-group reused for dashboard/audit-log |

Each of these follows the existing conventions already observed in the codebase: envelope responses (`respond::ok`/`message_with_data`), `#[model]` structs with `find_alive`/soft-delete helpers, and permission checks via `check_folder_permission` plus `user.has_role`/`has_permission_to`.

## Data Models

All new tables are additive migrations (Requirement 5.1), timestamped later than the existing migration set, never editing `2024_07_18_205049_create_permission_tables.rs` or any other existing file (Requirement 5.2). Each follows the existing migration style (`tx.schema().create(...)`, `table.foreign_id(...).constrained()`, explicit delete rule, `table.soft_deletes()`/`table.timestamps()` where applicable).

### `share_links`

| Column | Type | Notes |
|---|---|---|
| `id` | big increments | |
| `token_hash` | string, unique, indexed | SHA-256 of the random token; plaintext never stored (Req 6.9) |
| `shareable_type` | string | `"file"` or `"folder"` morph discriminator |
| `shareable_id` | big integer, indexed with `shareable_type` | |
| `role` | enum(`viewer`,`editor`) | |
| `expires_at` | nullable timestamp | |
| `block_download` | boolean, default false | |
| `created_by` | foreign id → `users`, cascade on delete | |
| `revoked_at` | nullable timestamp | revocation without row deletion, keeps audit trail |
| `created_at`, `updated_at` | timestamps | |

### `file_versions`

| Column | Type | Notes |
|---|---|---|
| `id` | big increments | |
| `file_id` | foreign id → `files`, cascade on delete | indexed |
| `version_number` | integer | monotonically increasing per file |
| `size` | string (mirrors `files.size` convention) | |
| `content_hash` | string | SHA-256 of stored content |
| `storage_path` | string | separate object path from the live file |
| `created_by` | foreign id → `users`, cascade on delete | |
| `created_at` | timestamp | |

Unique index on (`file_id`, `version_number`).

### `file_stars`

| Column | Type | Notes |
|---|---|---|
| `id` | big increments | |
| `user_id` | foreign id → `users`, cascade on delete | |
| `starrable_type` | string | `"file"` or `"folder"` |
| `starrable_id` | big integer | |
| `created_at` | timestamp | |

Unique index on (`user_id`, `starrable_type`, `starrable_id`) — this is what makes star/unstar idempotent (Requirement 9.1): starring is "insert if absent," unstarring is "delete if present."

### `comments`

| Column | Type | Notes |
|---|---|---|
| `id` | big increments | |
| `file_id` | foreign id → `files`, cascade on delete | indexed |
| `user_id` | foreign id → `users`, cascade on delete | |
| `body` | text | |
| `created_at`, `updated_at` | timestamps | |

### `comment_mentions`

| Column | Type | Notes |
|---|---|---|
| `id` | big increments | |
| `comment_id` | foreign id → `comments`, cascade on delete | |
| `mentioned_user_id` | foreign id → `users`, cascade on delete | |
| `created_at` | timestamp | |

### `activity_log`

Named to match the convention Requirement 12.7/2.4 requires verifying against laravel-activitylog-rust's own schema. Until the Reference_Doc confirms the exact column set, this design uses the Spatie PHP `laravel-activitylog` schema (the Rust port's documented goal is parity with it) as the placeholder shape, to be revised if the Compatibility_Report finds a difference:

| Column | Type | Notes |
|---|---|---|
| `id` | big increments | |
| `log_name` | nullable string | |
| `description` | string | |
| `subject_type` | string | morph discriminator, e.g. `"App\Models\File"` — must match the `model_type` convention from Requirement 2.4 |
| `subject_id` | big integer, indexed with `subject_type` | |
| `causer_type` | nullable string | |
| `causer_id` | nullable big integer | |
| `properties` | json, nullable | old/new values |
| `created_at`, `updated_at` | timestamps | |

### `upload_sessions` and `upload_session_parts`

| Table | Column | Type | Notes |
|---|---|---|---|
| `upload_sessions` | `id` | big increments | |
| | `user_id` | foreign id → `users`, cascade on delete | |
| | `folder_id` | foreign id → `folders`, cascade on delete | |
| | `file_name` | string | |
| | `declared_size` | big integer | |
| | `part_size` | integer | |
| | `status` | enum(`in_progress`,`completed`,`expired`) | |
| | `last_activity_at` | timestamp | drives the 24h expiry sweep |
| | `created_at`, `updated_at` | timestamps | |
| `upload_session_parts` | `id` | big increments | |
| | `upload_session_id` | foreign id → `upload_sessions`, cascade on delete | |
| | `part_index` | integer | |
| | `temp_path` | string | |
| | `created_at` | timestamp | |

Unique index on (`upload_session_id`, `part_index`) makes re-sending a part a replace, not a duplicate (Requirement 11.2).

### Per-user quota storage

Simplest additive option consistent with "preserve all rows in `users`" (Requirement 5.3): a new `user_quotas` table rather than new columns on `users`, so the existing `users` table is untouched:

| Column | Type | Notes |
|---|---|---|
| `user_id` | foreign id → `users`, primary key, cascade on delete | |
| `quota_bytes` | big integer, default 16106127360 (15 GiB) | |
| `used_bytes` | big integer, default 0 | updated transactionally per Requirement 8.4 |
| `updated_at` | timestamp | |

### `shared_drives`

| Column | Type | Notes |
|---|---|---|
| `id` | big increments | |
| `name` | string | |
| `root_folder_id` | foreign id → `folders`, cascade on delete | the drive's root folder |
| `created_by` | foreign id → `users`, cascade on delete | |
| `created_at`, `updated_at` | timestamps | |

`folders` gains no new column in this design; instead a folder's membership in a shared drive is determined by ancestry to a `shared_drives.root_folder_id`, keeping the existing `folders` schema untouched (Requirement 5.3 preserves existing rows/shape).

### `file_requests`

| Column | Type | Notes |
|---|---|---|
| `id` | big increments | |
| `folder_id` | foreign id → `folders`, cascade on delete | |
| `token_hash` | string, unique | same hashing approach as `share_links` |
| `created_by` | foreign id → `users`, cascade on delete | |
| `expires_at` | nullable timestamp | |
| `created_at` | timestamp | |

### Migration ordering and reversibility (Requirement 5.6)

Each new migration's `down` drops only the table(s) it created, in reverse dependency order (e.g., `upload_session_parts` before `upload_sessions`), mirroring the existing codebase's one-migration-per-table convention.

## Correctness Properties

*A property is a characteristic or behavior that should hold true across all valid executions of a system — essentially, a formal statement about what the system should do. Properties serve as the bridge between human-readable specifications and machine-verifiable correctness guarantees.*

These properties describe the **future implementation's** required behavior (Requirements 5–15); they are recorded now so the later implementation phase has machine-verifiable targets, consistent with the "Writing Order" rule to complete prework before writing this section. They are not implemented by this spec phase (Requirement 16.1).

### Property 1: New migrations preserve existing rows

For all pre-existing sets of rows in `users`, `folders`, `files`, `folder_shortcuts`, `file_shortcuts`, `roles`, `permissions`, `model_has_roles`, `model_has_permissions` and `role_has_permissions`, running every new migration against a database holding those rows leaves the row count and content of each table unchanged.

**Validates: Requirements 5.3, 15.3**

### Property 2: Share_Link creation stores valid, well-formed grants

For all authorized requests to create a Share_Link for a file or folder with any role in `{viewer, editor}`, any optional expiry, and any download-block flag, the created record has a token of at least 32 bytes of entropy, a role equal to the requested role, and the flags passed through unchanged.

**Validates: Requirements 6.1**

### Property 3: Share_Link token grants exactly its role's access

For all created, non-expired, non-revoked Share_Links and all requests presenting that Share_Link's token, the request is granted precisely the access defined by the Share_Link's role, without requiring an account.

**Validates: Requirements 6.2**

### Property 4: Invalid tokens are rejected uniformly

For all tokens that are expired, revoked, or unknown, a request presenting that token receives HTTP 404 with no item metadata in the response body.

**Validates: Requirements 6.3**

### Property 5: Download-blocked links still allow preview

For all Share_Links with the download-block flag set, preview requests succeed and return preview data, while download requests are rejected with HTTP 403.

**Validates: Requirements 6.4**

### Property 6: Revocation is a one-way transition

For all Share_Links, revoking the link causes every subsequent request presenting its token to be rejected, regardless of how many requests succeeded before the revocation.

**Validates: Requirements 6.5**

### Property 7: Share_Link listing exposes exactly the defined fields

For all items with one or more Share_Links, listing the item's Share_Links returns, for each one, its token, role, expiry, download flag, creator and creation time, and no additional sensitive field.

**Validates: Requirements 6.6**

### Property 8: Only owners and folder admins can manage Share_Links

For all users lacking ownership or admin rights on an item, and all attempts to create, list, or revoke a Share_Link on that item, the response is HTTP 403.

**Validates: Requirements 6.7**

### Property 9: File permission falls back to parent folder

For all files that have no file-level permission grant, the effective permission check for that file equals the effective permission check for its parent folder.

**Validates: Requirements 6.8**

### Property 10: Share_Link tokens are never stored in plaintext

For all created Share_Links, the stored token field is a one-way hash of the generated token, and the plaintext token value appears in the HTTP response body only once — the creation response — and never in any subsequent response.

**Validates: Requirements 6.9**

### Property 11: Overwriting a file preserves its prior content as a version

For all existing files and all new content used to replace them, after the replace operation completes, a File_Version exists whose stored content matches the file's content immediately before the replace, and whose recorded file id, size, content hash, creator and creation time are consistent with that prior state.

**Validates: Requirements 7.1, 7.2**

### Property 12: Version retention enforces the configured limit

For all files that accumulate more File_Versions than the configured limit (default 20), after each version beyond the limit is created, the oldest remaining File_Version and its stored content no longer exist, and the number of remaining versions is at most the limit.

**Validates: Requirements 7.3**

### Property 13: Restoring a version round-trips content by hash

For all files with at least one File_Version, restoring that version first stores the file's current content as a new File_Version, and then sets the file's content such that its hash equals the hash recorded on the restored File_Version.

**Validates: Requirements 7.4, 7.8**

### Property 14: Version listing is strictly descending by version number

For all files with two or more File_Versions, listing them returns the versions ordered by version number from highest to lowest.

**Validates: Requirements 7.5**

### Property 15: Version access is gated like the file itself

For all requests to list or restore versions of a nonexistent file, the response is HTTP 404; for all such requests from a user without access to an existing file, the response is HTTP 403.

**Validates: Requirements 7.6**

### Property 16: Permanent file deletion removes all versions

For all files with one or more File_Versions, permanently deleting the file results in none of its File_Versions or their stored content remaining.

**Validates: Requirements 7.7**

### Property 17: Used bytes always equal the sum of current file and version sizes

For all users and all sets of files and File_Versions they own at a given time (excluding permanently deleted files), the used-bytes value returned by the Quota_Service — whether read directly or produced by an explicit recalculation — equals the sum of the sizes of that user's current files and File_Versions.

**Validates: Requirements 8.2, 8.5, 8.6**

### Property 18: Uploads that would exceed quota are rejected before any write

For all combinations of a user's current used bytes, their quota, and an incoming upload size, if used bytes plus upload size would exceed the quota, the upload is rejected with HTTP 413 and the response reports the current used and quota bytes, and no content is written to storage.

**Validates: Requirements 8.3**

### Property 19: Quota usage updates atomically with the triggering change

For all sequences of file, File_Version, or trash-item creation and permanent deletion, after each operation completes, the owner's used-bytes value reflects that operation — there is no intermediate state, visible to a concurrent reader, where the operation has taken effect on files but not yet on used bytes, or vice versa.

**Validates: Requirements 8.4**

### Property 20: Unparseable size strings are treated as zero, with a warning

For all string values of `files.size` that do not parse as a non-negative integer (including empty strings, non-numeric text, and negative numbers), the Quota_Service treats the value as zero when summing usage, and logs a warning containing that file's id.

**Validates: Requirements 8.7**

### Property 21: Starring is idempotent

For all users and all files or folders, repeating the same star request after it has already succeeded leaves the starred state unchanged, and repeating the same unstar request after it has already succeeded leaves the unstarred state unchanged.

**Validates: Requirements 9.1**

### Property 22: Starred view shows only the user's own accessible stars

For all users and all sets of starred items across all users, the Starred view for one user returns exactly the items that user has starred and still has access to — never another user's stars, and never an item the user can no longer access.

**Validates: Requirements 9.2**

### Property 23: Recent view is ordered and capped correctly

For all users and all sets of items with varying `updated_at` values, the Recent view returns only items belonging to the set of items the user can access, ordered by `updated_at` descending, with no more than 50 items on any one page.

**Validates: Requirements 9.3, 9.10**

### Property 24: Shared-with-me reflects exactly the sharing graph

For all users, the Shared-with-me view returns exactly the items reachable through a folder role granted to that user or through a Share_Link created by a different user, and no items reachable only through the user's own ownership or own Share_Links.

**Validates: Requirements 9.4**

### Property 25: Trash purge deletes only items past the retention window

For all soft-deleted items with any `deleted_at` value, after the Trash_Purger runs, an item, its stored content, and its File_Versions are permanently deleted if `deleted_at` is more than 30 days in the past (unconditionally, with no other precondition), and items whose `deleted_at` is within 30 days remain in the trash.

**Validates: Requirements 9.5, 9.9**

### Property 26: Days-remaining is computed consistently with the purge window

For all trashed items, the days-remaining value shown when listing the trash equals 30 minus the number of whole days elapsed since `deleted_at`, and is never negative.

**Validates: Requirements 9.6**

### Property 27: A single item's purge failure does not stop the batch

For all batches of items eligible for purging where exactly one item's deletion fails for any reason, the Trash_Purger logs that item's id and error, and every other eligible item in the batch is still purged.

**Validates: Requirements 9.7**

### Property 28: Generated thumbnails never exceed the bounding box

For all uploaded image files of any original dimensions, the generated thumbnail's width and height are each less than or equal to 320 pixels.

**Validates: Requirements 10.1**

### Property 29: Thumbnail access mirrors source file access

For all existing thumbnails and all requesting users, a thumbnail request succeeds or is denied under exactly the same access rule that would apply to a request for the thumbnail's source file.

**Validates: Requirements 10.2**

### Property 30: Thumbnail failures degrade without blocking upload

For all uploaded files for which thumbnail generation fails, the upload itself still succeeds, the job records the failure, and a type-icon placeholder is returned in place of a thumbnail.

**Validates: Requirements 10.3**

### Property 31: Deleting a file deletes its thumbnail

For all files that have a generated thumbnail, permanently deleting the file results in the thumbnail no longer existing.

**Validates: Requirements 10.5**

### Property 32: Upload session creation returns a usable session

For all valid init requests (non-empty file name, positive size, existing target folder) that do not exceed the requesting user's quota, an Upload_Session is created in `in_progress` status and a session id and part size are returned.

**Validates: Requirements 11.1**

### Property 33: Re-sending a part replaces rather than duplicates it

For all Upload_Sessions, all part indexes, and all sequences of one or more sends of that index, exactly one stored copy exists for that index after each send, and it contains the most recently sent bytes (the earlier copy is replaced, with no error).

**Validates: Requirements 11.2, 11.10**

### Property 34: Completing an upload assembles parts in order and verifies size

For all Upload_Sessions where every declared part index has been received, calling complete assembles the parts in ascending index order into content whose size equals the declared size, creates the file with that content, and removes the temporary parts.

**Validates: Requirements 11.3**

### Property 35: Incomplete or mismatched completion is rejected without losing the session

For all Upload_Sessions where at least one part is missing, or where the assembled size would differ from the declared size, calling complete returns HTTP 422 naming the missing indexes or the size mismatch, and the Upload_Session still exists afterward in its prior state.

**Validates: Requirements 11.4**

### Property 36: Querying a session reports exactly the parts received

For all Upload_Sessions at any point during upload, querying the session returns the set of part indexes for which a part is currently stored, and no others.

**Validates: Requirements 11.5**

### Property 37: Inactive sessions expire and release temporary storage

For all Upload_Sessions whose last activity is more than 24 hours in the past, the session's temporary parts no longer exist and its status is `expired`.

**Validates: Requirements 11.6**

### Property 38: Chunked upload size is bounded by quota, not by the single-request limit

For all chunked uploads whose declared size exceeds `UPLOAD_MAX_SIZE_MB` but does not exceed the user's remaining quota, the upload is permitted to proceed.

**Validates: Requirements 11.7**

### Property 39: Folder upload creates missing subfolders and preserves uniqueness

For all folder uploads supplying a set of relative file paths, every subfolder named in those paths exists after the upload completes, and the existing `(name, folder_id)` uniqueness rule on `files` holds for every created file.

**Validates: Requirements 11.8**

### Property 40: Comments are recorded with author, file and time

For all users with view rights on a file and all comment bodies, posting the comment results in a stored comment with that author, that file's id, and a creation timestamp.

**Validates: Requirements 12.1**

### Property 41: Mentions are recorded only for users with access

For all comment bodies containing zero or more `@username` references, when the comment is posted (the `comment_posted` precondition), a mention record is created for each referenced username that both exists and has access to the file, and for no other reference. No mention record exists for a comment that was not posted.

**Validates: Requirements 12.2**

### Property 42: Every lifecycle action is logged with actor, subject and time

For all occurrences of create, rename, move, delete, restore, share, or download on a file or folder, an Activity_Log entry is recorded with that action, the subject's type and id, the causer's id, and the time of the action.

**Validates: Requirements 12.3**

### Property 43: Activity feed is ordered and access-filtered

For all items and all users, the activity feed for an item returns that item's entries in descending time order, limited to users who can access the item.

**Validates: Requirements 12.4**

### Property 44: Audit log filtering returns exactly the matching entries

For all Admin queries specifying any combination of user, action and date range filters, the returned entries are exactly those Activity_Log entries matching all specified filters.

**Validates: Requirements 12.5**

### Property 45: Audit log is admin-only

For all users without admin rights, requesting the audit log results in HTTP 403.

**Validates: Requirements 12.6**

### Property 46: Metadata search returns only items matching every given filter

For all combinations of file-type, date-range and owner filters, and all backing datasets, a search request returns only accessible items that match every filter that was supplied.

**Validates: Requirements 13.1**

### Property 47: Content search matches extracted text

For all txt, pdf and docx files whose text can be extracted, a search for text contained in that extracted text returns the file among the results.

**Validates: Requirements 13.3**

### Property 48: A single file's extraction failure does not exclude other files

For all sets of files where extraction fails for exactly one file, that file is excluded from the content index while every other file's extracted text remains searchable.

**Validates: Requirements 13.4**

### Property 49: Dashboard totals equal the underlying sums

For all datasets of users and files, the admin dashboard's reported total users, total files and total used bytes equal the actual count of users, count of files, and sum of used bytes in that dataset.

**Validates: Requirements 13.5**

### Property 50: Disk-usage status follows the threshold mapping

For all disk-usage percentages, the dashboard reports status `error` when usage exceeds 90 percent, status `warning` when usage is between 70 and 90 percent inclusive, and otherwise a normal status, with no percentage mapping to more than one status.

**Validates: Requirements 13.6**

### Property 51: Shared drive root folders are owned by the drive

For all shared drives created by an Admin, the drive's root folder's ownership resolves to the shared drive, not to the creating Admin or any single member.

**Validates: Requirements 14.1**

### Property 52: Shared drive files survive member removal

For all shared drives and all sequences of member removal or deletion, every file that was in the shared drive before the removal is still present afterward.

**Validates: Requirements 14.2**

### Property 53: Shared drive content is attributed to the drive for quota

For all folders belonging to a shared drive and all files uploaded into them by any member, the Quota_Service attributes that content's bytes to the shared drive's accounting and not to the uploading member's personal quota.

**Validates: Requirements 14.3**

### Property 54: File-request links accept uploads only into their target folder

For all file requests created for a folder, an upload submitted through that request's link is placed into that folder and not into any other folder, and the upload does not require an account.

**Validates: Requirements 14.4**

### Property 55: File-request uploads are rejected by quota or expiry, with quota taking precedence

For all file-request uploads and all link states: if the upload would exceed the folder owner's remaining quota, it is rejected with HTTP 413 whether or not the link has expired; if the link has expired and the upload does not exceed the remaining quota, it is rejected with HTTP 410.

**Validates: Requirements 14.5, 14.7, 14.8**

### Property 56: Permission_Service parity holds across a package switch

Where Requirement 2 recommends `adopt` or `adopt after change`, for all Permission_Service function calls and all underlying data, the result returned by the existing Permission_Service equals the result returned by the laravel-permission-rust-backed replacement for the same call and the same data.

**Validates: Requirements 15.5**

### Front-end properties (Requirements 6–14, 18, 19)

Properties 57 to 75 cover the pure TypeScript modules under `resources/js/lib/browser/`. After reflection, the sort and sort-toggle behaviours stay separate (one orders items, one transitions state), and the selection, action-availability and drop properties stay separate because each has a different input space. Rendering and layout criteria are covered by component examples, not properties.

### Property 57: Sorting lists folders first and orders by the chosen column

For all lists of items, all sort columns in `{name, size, modified}` and both directions, the sorted list is a permutation of the input, every folder precedes every file, and within the folders and within the files the items are ordered by the chosen column in the chosen direction.

**Validates: Requirements 18.3, 18.4**

### Property 58: Selecting a sort header toggles direction

For all sort states and all columns, selecting a column that is not the current sort column yields ascending order on that column, and selecting the current column flips its direction, so selecting it twice returns the original direction.

**Validates: Requirements 18.3**

### Property 59: Selection reducer follows its event rules

For all item lists and all Selections, select-all yields exactly the keys of the open folder's items; a context-menu event on an item inside the Selection leaves the Selection unchanged; a context-menu event on an item outside the Selection yields a Selection containing only that item; and pruning removes exactly the keys that are no longer visible.

**Validates: Requirements 18.8, 18.9, 18.10**

### Property 60: Offered actions never exceed permitted actions

For all Selections and all per-item permission sets, every action in the toolbar and menu set is permitted for every item in the Selection; `rename` is offered only when exactly one item is selected; and for any item marked read-only, rename, move, cut and delete are absent.

**Validates: Requirements 14.11, 18.6, 18.7, 18.22**

### Property 61: Invalid drops are rejected and valid drops are accepted

For all folder trees, dragged Selections and target folders, `validateDrop` rejects the drop when the target is in the dragged set, is a descendant of a dragged folder, or the user lacks edit rights on the target, and accepts it otherwise. A rejected drop leaves every item's parent unchanged.

**Validates: Requirements 18.15, 18.16**

### Property 62: Upload queue never exceeds three concurrent transfers

For all sequences of enqueue, finish, fail and cancel events, the number of `uploading` transfers is never greater than 3, a transfer starts only when a slot is free, queued transfers start in enqueue order, and every enqueued transfer ends in exactly one of the states `queued`, `uploading`, `completed`, `failed`, `expired` or `cancelled`.

**Validates: Requirements 11.11, 11.15**

### Property 63: Transfer controls match transfer status

For all transfers, a cancel control is offered if and only if the status is `queued` or `uploading`, and a retry control is offered if and only if the status is `failed` or `expired`.

**Validates: Requirements 11.12, 11.13**

### Property 64: Batch admission partitions files and keeps valid ones

For all batches of files, remaining quota, single-request limit and allowed types, `admitBatch` returns an accepted list and a rejected list that together contain every file exactly once; each rejected file carries a reason; the total size of the accepted files does not exceed the remaining quota; and every file that fits all limits, taken in order against the remaining quota, is accepted.

**Validates: Requirements 8.9, 11.20**

### Property 65: Conflict resolution applies decisions and keeps names unique

For all batches, sets of existing names and decision sequences: `skip` removes the file from the enqueued set; `replace` enqueues it as a replacement; `keep both` enqueues it under a name that differs from every existing name and every other name in the batch and keeps the original base name and extension; and when apply-to-all is chosen, every remaining conflict of the same batch receives that decision.

**Validates: Requirements 11.17, 11.18, 11.19**

### Property 66: Retry sends exactly the missing parts

For all part counts and all sets of already received part indexes, a retry sends exactly the indexes in `[0, count)` that are not in the received set, and sends none when the set is complete.

**Validates: Requirements 11.13**

### Property 67: Inline rename rejects empty and duplicate names

For all candidate names and all sets of sibling names, the inline rename check rejects a name that is empty or only whitespace, or equal to a sibling's name other than the item's own current name, with a message, and accepts every other name.

**Validates: Requirements 18.12**

### Property 68: Bulk results split into applied items and listed failures

For all bulk action results, the summary lists exactly the failed items with their reasons, keeps exactly the successful items as applied, and the two sets are disjoint and together cover the Selection.

**Validates: Requirements 18.17**

### Property 69: Shortcuts are suppressed while typing

For all key events and all focus contexts, when the focus is in a text input, textarea, contenteditable element or open dialog, `resolveShortcut` returns no command for select-all, Enter, F2, Delete, cut, copy and paste; and when the focus is on the list, each documented key maps to its documented command.

**Validates: Requirements 18.10, 18.11, 18.12, 18.13, 18.14, 18.18**

### Property 70: Active filters and chips agree, and search text stays out of the URL

For all sets of filters, the displayed chips correspond one to one with the active filters, and removing a chip removes exactly that filter. For all search strings, the URL and history state produced by the Browser_Shell do not contain the search string.

**Validates: Requirements 13.8, 13.9**

### Property 71: View preference round trip

For all view modes in `{list, grid}`, writing the mode with `viewPrefs` and then reading it returns the same mode, and reading with no stored value returns a documented default.

**Validates: Requirements 18.2**

### Property 72: Preview navigation steps through the current folder's files

For all folders, sort orders and starting files, Next moves to the next file in sorted order and Previous to the previous file, stepping Next then Previous returns to the start, and the position stays inside the file list at both ends.

**Validates: Requirements 10.9**

### Property 73: Download control follows rights and link flags

For all combinations of download right and Share_Link block-download flag, the `PreviewPane` offers a download control if and only if the user has the right and no block-download flag applies.

**Validates: Requirements 10.12**

### Property 74: Mention segmentation round trip

For all comment bodies, concatenating the segments produced by `segmentComment` reproduces the body exactly, and the segments marked as mentions are exactly the `@username` tokens of the body.

**Validates: Requirements 12.9**

### Property 75: Layout mode is determined by container width

For all container widths, `layoutMode` returns `narrow` if and only if the width is below 640 px.

**Validates: Requirements 19.1, 19.3**

## Error Handling

This section describes error handling for both layers.

### Documentation-production layer (this spec phase)

- **Fetch failure**: a single status-check (`get_run`/`list_runs`) followed by at most one retry per URL (Requirement 1.9). If still failing, the Docs_Index records `failed` with the exact error message (Requirement 1.10), and the Compatibility_Report explicitly labels that package `unverified` rather than inferring its schema from the PHP ecosystem's documentation or from this design's placeholder guesses (e.g., the `activity_log` placeholder schema above must be confirmed or corrected once the real Reference_Doc is fetched).
- **Tool unavailability**: if TinyFish is unavailable, fall back to another fetch tool and record the substitution in the Docs_Index (Requirement 1.4), without changing the required content/header format of the Reference_Doc.
- **Partial sub-page failures**: if a main page is fetched successfully but a linked sub-page fails, the Reference_Doc still gets the main content; the missing sub-page is noted under its heading as failed, and the Docs_Index entry for that package still reflects the primary page's fetch status.

### Future-implementation layer (Requirements 5–16, for the later phase)

- **Authorization errors**: consistent with the existing `check_folder_permission` + `respond::forbidden` pattern — HTTP 403 for permission failures (Share_Link management, audit log, file-request-exceeding-folder-owner scope).
- **Not-found errors**: HTTP 404 for missing files/folders/sessions/tokens, matching existing `respond::not_found` usage; Share_Link 404s additionally omit all item metadata (Requirement 6.3) to avoid leaking existence of revoked/expired links.
- **Quota/size errors**: HTTP 413 before any write, both for normal uploads (Requirement 8.3) and file-request uploads (Requirement 14.5).
- **Expired-link errors**: HTTP 410 for expired file-request links whose upload is within quota (Requirement 14.7), distinguishing "was valid, now isn't" from "never existed" (404). Quota takes precedence: the quota check runs before the expiry check, so an upload that is both over quota and on an expired link gets HTTP 413 (Requirement 14.8).
- **Partial-completion errors**: HTTP 422 with structured detail (missing part indexes or size mismatch) for chunked-upload completion, keeping the Upload_Session intact so the client can retry (Requirement 11.4).
- **Best-effort subsystem failures**: thumbnail generation failures, text-extraction failures, and trash-purge failures on individual items are all designed to degrade gracefully — log and continue — rather than fail the parent operation (Requirements 10.3, 13.4, 9.7).
- **Bulk partial failure (Requirement 18.17)**: successful items stay applied. `BulkFailureDialog` lists each failed item with the API's reason. A 403 that slips past the client-side gating is reported the same way.
- **Upload rejections (Requirements 8.9, 11.20)**: one alert names each rejected file and its reason (quota, single-request size, disallowed type). Valid files in the same batch are still enqueued.
- **Transfer errors (Requirements 11.13, 11.4, 11.6)**: a failed transfer shows the server message and a retry control. HTTP 422 on complete keeps the Upload_Session, so retry re-sends only the missing parts. An expired session (24 hours) shows `expired` and retry starts a new session. HTTP 413 shows used and quota bytes.
- **Inline rename (Requirement 18.12)**: empty or duplicate names show an inline message and no request is sent.
- **Rejected drops (Requirement 18.16)**: nothing moves and no request is sent.
- **Preview failure (Requirement 10.11)**: a file the `PreviewPane` cannot display, or fails to load, falls back to name, size, type and download (when permitted).
- **Share_Link plain token (Requirement 6.12)**: the token appears only in the creation response. If the dialog is closed before copying, the user revokes and creates a new link.
- **Reference analysis inputs (Requirement 17)**: if a reference clone is missing or has no `LICENSE`, the analysis records that field as "not found" instead of inferring it. Agent configuration files are never opened or followed.
- **Migration safety**: every new migration must be additive only; if the Compatibility_Report's column-by-column analysis (Requirement 2.12) finds any difference against laravel-permission-rust's expected schema, the corrective migration is a new file, never an edit to the existing permission migration.

## Testing Strategy

### Documentation-production layer (this spec phase)

Deliverables in this layer are Markdown documents, not executable code, so they are verified by **example-based checks and structural review**, not property-based tests:
- Each of the 12 Reference_Docs exists at `docs/spatie-rust/<package>.md` with a header containing source URL, retrieval date, and version (or "version not stated").
- `docs/spatie-rust/README.md` lists all 12 packages with path/URL/date/status and ends with a fetched/failed count that matches the twelve entries.
- The Compatibility_Report contains the required sections for Requirements 2, 3 and 4 (one per package, including the five-table verdict breakdown and the Permission_Service function-mapping table), each citing a Reference_Doc section or source file.
- The medialibrary section lists the supported drivers and carries the Postgres risk flag if and only if Postgres is absent from them (Requirements 3.6, 3.9, 3.10).
- If the recommendation is `keep the Permission_Service`, the report states that existing checks stay on the Permission_Service and new checks may call laravel-permission-rust (Requirements 2.14, 2.15).
- `laranas/docs/ui-reference-analysis.md` exists and contains, for each reference, path, upstream URL, commit hash, package name, licence name and the verbatim copyright line (Requirements 17.1–17.3), a mapping table covering every pattern in 17.5 with a decision and a reason for each `skip` (17.4–17.6), the non-mapping concepts (17.7), the excluded agent config files (17.10) and the component reuse list (17.11). It sits in the Docs_Folder next to the Compatibility_Report (17.12).
- Smoke check: `package.json` lists neither `@cubone/react-file-manager` nor `@harryy/react-file-browser` (17.9), and a `THIRD_PARTY_NOTICES` entry exists for any source file that copies or closely adapts reference code (17.8).
- Spot-check: for packages marked `failed`/`unverified`, confirm the Compatibility_Report does not state a schema fact for that package as settled.

### Future-implementation layer (Requirements 5–16)

**Dual testing approach**, to be applied when that implementation work begins:
- **Unit and integration tests** for specific examples, edge cases, and anything infrastructure-facing or UI-facing that the prework above classified as not property-testable: migration file existence/content checks (5.1, 5.2, 5.4–5.9), the three new frontend pages and four new components (9.8, 14.6), the default-quota-value and admin-change path (8.1), the daily scheduling of the Trash_Purger (9.9), the existing-route response-shape and JWT-behavior regressions (15.1, 15.2), and the Docs_Folder content checklist (15.7).
- **Property-based tests (back end)** for Properties 1–56 above, each as a single property test per property, using a Rust property-testing library such as `proptest` (idiomatic for this codebase's Rust/`laravel-rust` stack) with a minimum of 100 iterations per test. Each test is tagged with a comment in the form:
  `// Feature: laranas-drive-parity, Property N: <property text>`
- **Property-based tests (front end)** for Properties 57–75, one `fast-check` property per property, run by Vitest in `*.test.ts` files next to the modules in `resources/js/lib/browser/`, each with `numRuns` of at least 100 and tagged `// Feature: laranas-drive-parity, Property N: <property text>`. Vitest is already used by the existing tests (`api.test.ts`, `models.test.ts`). `fast-check` is a new dev dependency (not a runtime dependency) and its addition is a front-end implementation task, not part of this spec phase. Property 62 drives the queue with generated event sequences and a fake transfer runner, so no network is used. Property 70 checks URL construction functions, not a real browser history.
- **Vitest component tests (front end examples)**, using Testing Library with jsdom (new dev dependencies, same note as above), for criteria that are UI wiring or rendering and not properties: sorting with folders first rendered in `MainList`, Selection and keyboard shortcuts in the shell, drop-target rejection feedback, upload queue concurrency in `TransferWidget`, `UploadConflictDialog` choices (all required by Requirement 19.7), plus: share action opens `ShareDialog` from toolbar, context menu and row menu (6.11); `ShareDialog` fields and copy-link only on creation (6.12); shared indicator (6.13); `VersionHistory` columns and restore confirmation (7.9, 7.10); `StorageMeter` (8.8); `Starred`, `Recent` and `SharedWithMe` render through `BrowserShell` with page-specific empty states (9.8, 9.11, 9.12); trash actions and days remaining (9.13); grid thumbnails and icons (10.8); `PreviewPane` open, Back or Escape restoring scroll, fallback for unsupported types (10.4, 10.9–10.11); `beforeunload` registered only while uploading and persistence of the queue across an Inertia visit (11.14, 11.16); widget collapsed in Narrow_Layout (11.21); `DetailsPanel` (12.8); filter chips and options menu in Narrow_Layout (13.7); `PermissionDialog` controls by admin right and the `FileRequest` page (14.9, 14.10); read-only lock (14.11); Narrow_Layout tap, long press, bottom action bar, bottom sheets, 44 px hit areas and `MobileNav` links (19.1–19.6). Layout assertions use a mocked `ResizeObserver` width.
- **Regression**: `resources/js/lib/api.test.ts` and `resources/js/types/models.test.ts` run unchanged (19.8).
- Properties that depend on time (Property 25, 26, 37) use an injectable/fake clock rather than real sleeps, consistent with testing a pure function of "now minus deleted_at."
- Properties that depend on external services (thumbnail image processing, text extraction) use the thinnest real implementation available or a mock at the I/O boundary, keeping the property itself about LaraNAS's own orchestration logic (e.g., Property 28 checks the resize *result*, not a specific image library's internals).
- Property 56 (Permission_Service parity) is model-based testing: it runs both implementations against the same generated role/permission data and asserts equal results, and only applies if Requirement 2's Compatibility_Report recommends switching away from the hand-written Permission_Service.
- New routes get at least one integration test exercising the full HTTP envelope (request → handler → response shape), matching the existing test conventions implied by `src/testing.rs` and the `respond::*` envelope helpers, satisfying Requirement 15.4's "automated tests for each new route and each new job."
