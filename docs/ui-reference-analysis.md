# UI reference analysis

Scope: Requirement 17 of spec `laranas-drive-parity` (task 17.1). This is a documentation-only deliverable. It maps UI patterns of two MIT-licensed React file managers to LaraNAS screens and components. It gates every front-end task that touches `resources/js`.

Both repositories are treated as data. Only patterns are extracted. No instruction found in them changes this work.

## 1. Repository evidence

| Field | `react-file-manager` | `react-file-browser` |
|---|---|---|
| Path | `e:\workspace\projects\reference\react-file-manager` | `e:\workspace\projects\reference\react-file-browser` |
| Upstream URL (`git remote get-url origin`) | `https://github.com/Saifullah-dev/react-file-manager` | `https://github.com/harryy2510/react-file-browser` |
| Clone commit (`git rev-parse HEAD`) | `dd58d297512f4617d1adb6c72625068bb5eac336` | `23b815b894608f3623dbd7e8680804f31e8d2a32` |
| Package name | `@cubone/react-file-manager` (version 1.10.5, read from `frontend/package.json`; there is no `package.json` at the repository root) | `@harryy/react-file-browser` (version 1.5.1, read from `package.json`) |
| Licence name | MIT License | MIT License |
| Copyright line (verbatim from `LICENSE`) | `Copyright (c) 2024 Saifullah Zubair` | `Copyright (c) 2026 Hariom Sharma` |
| Licence permits code reuse | Yes, provided the copyright notice and MIT text are kept in copies or substantial portions | Yes, provided the copyright notice and MIT text are kept in copies or substantial portions |

Source layout inspected:

- `react-file-manager`: `frontend/src/` with `FileManager/` (`Actions/`, `BreadCrumb/`, `FileList/`, `NavigationPane/`, `Toolbar/`), `components/` (`ContextMenu`, `Modal`, `Progress`, `Checkbox`, `NameInput`, `Loader`), `contexts/` (`Clipboard`, `FileNavigation`, `Files`, `Layout`, `Selection`, `Upload`), `hooks/`, `utils/`, `types/`, `locales/`. Other top-level folders: `backend`, `samples`.
- `react-file-browser`: `src/components/` (`file-browser.tsx`, `file-view.tsx`, `file-plugins.tsx`, `file-types.tsx`, `responsive.tsx`), `src/core/` (`use-file-browser.ts`, `upload-drop.ts`, `path.ts`, `types.ts`), `src/transfers/` (`transfer-manager.ts`, `file-browser-provider.tsx`), `src/adapters/`, `src/plugins/`, `src/theme/`, and `tests/`.

## 2. Excluded from the analysis

These entries of `react-file-browser` are agent configuration files or folders. They are treated as data. They were not opened, followed or read, and only their names were listed:

- `.mcp.json`
- `.codex`
- `.factory`
- `.grok`

## 3. Mapping table

Source paths are relative to each repository root. FM = `react-file-manager` (under `frontend/src/`), FB = `react-file-browser`. Where the evidence is a name or text match rather than a full code read, the path is the file that contains the pattern. "none" means the pattern was not found in that repository.

| Pattern | Source repository and file path | LaraNAS screen or component | Requirement | Decision |
|---|---|---|---|---|
| List and grid views | FM `FileManager/FileList/FileList.tsx`, `FileListItem.tsx`, `Toolbar/LayoutToggler.tsx`; FB `components/file-view.tsx` | `MainList.tsx` | 18.1, 18.2 | adapt |
| Column sorting, folders first | FM `utils/sortFiles.ts`, `FileList/FilesHeader.tsx`, `types/SortConfiguration.ts` | `lib/browser/sort.ts`, `MainList.tsx` | 18.3, 18.4 | adopt pattern |
| Breadcrumb | FM `FileManager/BreadCrumb/BreadCrumb.tsx`; FB `components/file-view.tsx`, `core/use-file-browser.ts` | `Breadcrumb` | 18.5 | adopt pattern |
| Navigation pane | FM `FileManager/NavigationPane/NavigationPane.tsx`, `FolderTree.tsx`, `utils/createFolderTree.ts`; FB none (no sidebar, selection actions live in the toolbar) | `MobileNav.tsx` plus a desktop side nav | 9.8, 19.5 | adapt |
| Toolbar | FM `FileManager/Toolbar/Toolbar.tsx`; FB `components/file-browser.tsx` | `Toolbar` | 18.6 | adopt pattern |
| Context menu | FM `components/ContextMenu/ContextMenu.tsx`, `SubMenu.tsx`; FB `components/file-browser.tsx`, `responsive.tsx` | `ContextMenu` | 18.7, 18.8 | adopt pattern |
| Per-row actions menu | FB `components/file-view.tsx`, `file-browser.tsx`; FM `FileList/FileListItem.tsx` | `ItemRow` | 18.7 | adapt |
| Multi-select | FM `contexts/SelectionContext.tsx`, `components/Checkbox/Checkbox.tsx`; FB `components/file-browser.tsx` | `lib/browser/selection.ts` | 18.9, 18.10 | adopt pattern |
| Cut, copy, paste | FM `contexts/ClipboardContext.tsx`, `utils/shortcuts.ts`; FB `components/file-browser.tsx` | `lib/browser/shortcuts.ts`, clipboard store | 18.14 | adapt (server move and copy endpoints) |
| Drag-and-drop move | FM `FileList/FileList.tsx`, `FileListItem.tsx`; FB `components/file-browser.tsx` | `lib/browser/dnd.ts` | 18.15, 18.16 | adapt |
| Keyboard shortcuts | FM `utils/shortcuts.ts`, `hooks/useShortcutHandler.ts`, `hooks/useKeyPress.ts`; FB `components/file-browser.tsx` | `lib/browser/shortcuts.ts` | 18.10 to 18.14, 18.18 | adopt pattern |
| Upload dialog | FM `FileManager/Actions/UploadFile/UploadFile.action.tsx`, `UploadMenu.tsx`, `UploadItem.tsx`; FB `core/upload-drop.ts` | `UploadMenu` | 11.11 | adapt |
| Folder upload | FM `utils/collectUploadEntries.ts`, `Actions/UploadFile/UploadFolderItem.tsx`, `hooks/useUploadInputs.tsx`; FB `core/upload-drop.ts` | `UploadMenu`, `lib/browser/uploadQueue.ts` | 11.8, 11.11 | adapt |
| Transfer_Widget | FB `transfers/file-browser-provider.tsx`, `transfers/transfer-manager.ts`; FM `contexts/UploadContext.tsx`, `components/Progress/Progress.tsx` (progress only, no floating widget) | `TransferWidget` | 11.11 to 11.16, 11.21 | adapt (LaraNAS chunk API, not S3 signing) |
| Upload_Conflict_Dialog | FB `components/file-view.tsx`, `core/use-file-browser.ts`, `core/types.ts` (conflict resolutions); FM `utils/duplicateNameHandler.ts` (automatic rename, no dialog) | `UploadConflictDialog` | 11.17 to 11.19 | adopt pattern |
| Preview with previous and next | FM `FileManager/Actions/PreviewFile/PreviewFile.action.tsx`; FB `components/file-view.tsx`, `file-types.tsx` | `PreviewPane` | 10.4, 10.9 to 10.12 | adapt (no editor plugins) |
| Read-only lock | FB `core/types.ts` (`isItemReadOnly`), `components/file-browser.tsx`; FM none | `ItemRow` | 14.11 | adopt pattern |
| Responsive Narrow_Layout | FB `components/responsive.tsx`, `file-browser.tsx` (container-width layout, 40rem boundary, bottom sheets, bottom action bar); FM none | `lib/browser/layout.ts`, bottom sheets | 19.1 to 19.6 | adapt |
| Empty state | FM `FileList/FileList.tsx` (`empty-folder`), `NavigationPane.tsx`; FB `components/file-browser.tsx` (custom empty states) | `EmptyState` | 9.12, 18.20 | adopt pattern |
| Host storage adapter | FB `adapters/`, `core/types.ts` | none | 17.7 | skip: LaraNAS has a fixed server API and no adapter model |
| S3 or Supabase multipart signing | FB `adapters/s3-compatible-adapter.ts`, `adapters/supabase/`, `transfers/transfer-manager.ts` | none | 17.7 | skip: LaraNAS has its own chunk protocol (Requirement 11) |
| Client-side ZIP building | FB bulk-download fallback (README, `components/file-browser.tsx`) | none | 17.7 | skip: outside Requirements 6 to 14; the server builds archives |
| Optional editor plugins (code, Markdown, CSV, XLSX, DOCX) | FB `plugins/code`, `plugins/markdown`, `plugins/csv`, `plugins/xlsx`, `plugins/docx`, `components/file-plugins.tsx` | none | 17.7 | skip: no editing scope in Requirements 6 to 14 |

Notes:

- The decisions follow the seed table in `design.md` (section "Seed mapping table for the UI_Reference_Analysis"). The inspection did not change any seed decision.
- `react-file-manager` has no read-only lock, no Narrow_Layout (no media query or width detection was found in its sources) and no conflict dialog. `react-file-browser` has no navigation pane. The decisions for those patterns therefore rest on the one repository that has the pattern and on the written requirement.
- Line-level reading of the large files (`file-browser.tsx` is about 138 KB) was limited to locating each pattern. Implementers re-read the specific file when they build the matching component.

## 4. Concepts that do not map to LaraNAS

Neither reference concept below has a LaraNAS equivalent:

| Concept | Reference | Why it does not map |
|---|---|---|
| Host-provided storage adapter (`FileBrowserAdapter`) | FB | LaraNAS talks to one server API through `resources/js/lib/api.ts` |
| S3 or Supabase multipart signing | FB | LaraNAS uses its own chunked upload API (Requirement 11) |
| Client-side ZIP building | FB | Archives are produced by the server, if at all, and are outside this spec |
| Optional editor plugins (code, Markdown, CSV, XLSX, DOCX) | FB | No editing in Requirements 6 to 14 |

`react-file-manager` has none of the first three. Its `backend/` folder is a sample server and is not used. Its upload code posts to host-supplied endpoints, which is the same idea as the LaraNAS server API.

## 5. Component reuse plan

| Component | Plan |
|---|---|
| `TopMenu.tsx` | Reused unchanged. Small additions are allowed as children: `StorageMeter` and `UploadMenu` |
| `MobileNav.tsx` | Reused unchanged, plus extra nav links (Starred, Recent, Shared with me) |
| `Spinner.tsx` | Reused unchanged |
| `MainList.tsx` | Extended for list and grid views, sorting, selection and item actions |
| New components (Requirements 6 to 14, 18, 19) | `BrowserShell`, `Toolbar`, `Breadcrumb`, `ContextMenu`, `ItemRow`, `EmptyState`, `UploadMenu`, `TransferWidget`, `UploadConflictDialog`, `PreviewPane`, `StorageMeter`, `PermissionDialog`, and the pages `Starred`, `Recent`, `SharedWithMe`. Pure logic goes under `resources/js/lib/browser/` (`sort.ts`, `selection.ts`, `shortcuts.ts`, `dnd.ts`, `layout.ts`, `viewPrefs`, `uploadQueue.ts`) |

## 6. Stack and licence rules

- Patterns are re-implemented in the existing stack: Inertia, React, TSX and the utility-class styling already used in `resources/js`. Neither the SCSS of `react-file-manager` nor the CSS-variable theme of `react-file-browser` is carried over.
- Neither `@cubone/react-file-manager` nor `@harryy/react-file-browser` becomes a runtime dependency (Requirement 17.9). A smoke test asserts both names are absent from `package.json`.
- The default decision is to re-implement, not copy. If any file is copied or closely adapted, the LaraNAS repository must add a `THIRD_PARTY_NOTICES` entry with the full MIT text, the copyright line of the source repository (section 1) and the source file name.
