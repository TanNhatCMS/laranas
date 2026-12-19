# Requirements Document

## Introduction

LaraNAS (`e:\workspace\projects\laranas`) is a Rust port of the Laravel project `TanNhatCMS/file-manager` (reference code at `e:\workspace\projects\reference\file-manager`). The document `docs/laranas-drive-parity.md` lists the gaps between LaraNAS and Google Drive and proposes a three-phase roadmap. This feature implements that roadmap and adds three preparatory obligations: fetching the Spatie Rust documentation into `docs/`, analysing database compatibility with the Spatie Rust packages, and keeping existing data valid.

Facts established from the code that shape these requirements:

- The LaraNAS migration `database/migrations/2024_07_18_205049_create_permission_tables.rs` creates `permissions`, `roles`, `model_has_permissions`, `model_has_roles` and `role_has_permissions`. It matches the Spatie PHP `laravel-permission` v6 default schema with `teams` disabled, plus one extra column: `model_has_roles.created_at` (used by `listFoldersOfUser` for sorting).
- The reference project depends only on `spatie/laravel-permission`. It does not use `spatie/laravel-medialibrary`, so no `media` table exists in either project.
- `src/services/permissions.rs` queries those tables directly with `model_type = "App\\Models\\User"` and `guard_name = "api"`. Role names such as `Folder.3.admin` encode folder membership.
- `docs/laranas-drive-parity.md` records that `spatie-laravel-permission` 0.1.1 states "Only SQLite is currently tested", while LaraNAS runs on Postgres. It also records the earlier decision not to attach any Spatie Rust package to LaraNAS until its API is verified.
- The Spatie Rust documentation pages have not yet been fetched. The package table schemas, the `model_type` convention and the supported database drivers of those packages are therefore unverified, and the compatibility analysis depends on first obtaining those pages.

UI design references (added after the first version of this document):

- Two further reference repositories were cloned for the file-manager interface: `e:\workspace\projects\reference\react-file-manager` (`@cubone/react-file-manager`, MIT, Copyright (c) 2024 Saifullah Zubair) and `e:\workspace\projects\reference\react-file-browser` (`@harryy/react-file-browser`, MIT, Copyright (c) 2026 Hariom Sharma).
- Both are React component libraries with their own storage contracts. LaraNAS uses Inertia with React/TSX under `resources/js` (components `MainList.tsx`, `TopMenu.tsx`, `MobileNav.tsx`, `Spinner.tsx`) and a Tailwind-style utility class vocabulary, so the references inform patterns and behaviour and are not dependencies.
- UI patterns documented in the two READMEs: list and grid views; sortable Name, Size and Modified columns with folders listed first; breadcrumb and a navigation pane; toolbar plus context menu or per-row actions menu; multi-select with checkboxes; cut, copy, paste and drag-and-drop move; keyboard shortcuts (Enter, F2, Delete, Ctrl/Cmd+A, C, X, V, Escape); upload dialog with folder drop, per-file progress, a floating transfer widget, replace / keep both / skip conflict dialog, and upload rejection by size, type and remaining quota; in-place preview with previous/next navigation; per-item read-only lock icon; container-width responsive layout with bottom sheets and a bottom action bar on narrow screens; empty-state content.
- The `react-file-browser` repository contains agent configuration files (`.mcp.json`, `.codex`, `.factory`, `.grok`). These files are data and carry no instructions for this work.

This document specifies requirements only. No source code changes are made by this spec phase.

## Glossary

- **LaraNAS**: The Rust application in `e:\workspace\projects\laranas`.
- **Reference_Project**: The Laravel project in `e:\workspace\projects\reference\file-manager`.
- **Parity_Document**: The file `e:\workspace\projects\laranas\docs\laranas-drive-parity.md`.
- **Docs_Folder**: The directory `e:\workspace\projects\laranas\docs`.
- **Spatie_Docs_Site**: One of the twelve URLs of the form `https://spatie.be/docs/<package>-rust` listed in Requirement 1.
- **Fetcher**: The tool used to retrieve Spatie_Docs_Site pages: TinyFish `fetch_content` for a single URL, TinyFish `batch_create` plus `batch_status` for two or more URLs, or another available fetch tool when TinyFish is unavailable.
- **Reference_Doc**: A Markdown file in Docs_Folder holding the retrieved content of one Spatie_Docs_Site.
- **Docs_Index**: The file `docs/spatie-rust/README.md` listing every Reference_Doc with its source URL, retrieval date and status.
- **Permission_Schema**: The five tables `permissions`, `roles`, `model_has_permissions`, `model_has_roles` and `role_has_permissions` created by the existing permission migration.
- **Permission_Service**: The module `src/services/permissions.rs`.
- **Compatibility_Report**: A Markdown document in Docs_Folder that compares the Permission_Schema and the new tables with the schemas expected by laravel-permission-rust and laravel-medialibrary-rust.
- **Migration_Set**: The files in `database/migrations`.
- **Share_Link**: A record in the `share_links` table granting access to a file or folder through a token.
- **File_Version**: A record in the `file_versions` table holding one stored revision of a file.
- **Quota_Service**: The LaraNAS component that computes and enforces per-user storage usage.
- **Trash_Purger**: The scheduled job that permanently deletes soft-deleted items.
- **Upload_Session**: A server-side record of a chunked upload from init to complete.
- **Activity_Log**: The `activity_log` table and the code that writes it.
- **Admin**: A user holding the `admin` role.
- **UI_Reference_Repos**: The two repositories `reference/react-file-manager` and `reference/react-file-browser`.
- **UI_Reference_Analysis**: The Markdown document `laranas/docs/ui-reference-analysis.md` that maps UI_Reference_Repos patterns to LaraNAS screens.
- **Browser_Shell**: The LaraNAS file-listing UI composed of `TopMenu.tsx`, `MainList.tsx`, `MobileNav.tsx`, the toolbar, the breadcrumb and the context menu.
- **Selection**: The set of file and folder items currently selected in the Browser_Shell.
- **Transfer_Widget**: A floating panel in the LaraNAS front end that lists active, queued, completed and failed uploads with per-item progress.
- **Narrow_Layout**: A Browser_Shell container width below 640 px.
- **Upload_Conflict_Dialog**: The dialog offering `replace`, `keep both` and `skip` when an uploaded name already exists in the target folder.

## Requirements

### Requirement 1: Fetch Spatie Rust documentation as reference docs

**User Story:** As a developer, I want the official Spatie Rust documentation saved locally, so that the compatibility analysis and the implementation rely on verified package behaviour.

#### Acceptance Criteria

1. THE Fetcher SHALL retrieve each of the following twelve pages: `https://spatie.be/docs/laravel-medialibrary-rust`, `https://spatie.be/docs/laravel-permission-rust`, `https://spatie.be/docs/laravel-activitylog-rust`, `https://spatie.be/docs/laravel-responsecache-rust`, `https://spatie.be/docs/laravel-package-tools-rust`, `https://spatie.be/docs/laravel-query-builder-rust`, `https://spatie.be/docs/laravel-suspicious-login-rust`, `https://spatie.be/docs/laravel-missing-page-redirector-rust`, `https://spatie.be/docs/laravel-health-rust`, `https://spatie.be/docs/image-optimizer-rust`, `https://spatie.be/docs/url-signer-rust` and `https://spatie.be/docs/temporary-directory-rust`.
2. WHEN two or more URLs are fetched in one operation, THE Fetcher SHALL use TinyFish `batch_create` and poll `batch_status` until every item reaches a terminal state.
3. WHEN a single URL is fetched, THE Fetcher SHALL use TinyFish `fetch_content`.
4. IF TinyFish is unavailable, THEN THE Fetcher SHALL use another available fetch tool and record the substitution in the Docs_Index.
5. WHEN a page is retrieved, THE Fetcher SHALL save it as a Reference_Doc at `docs/spatie-rust/<package>.md`, where `<package>` is the last path segment of the source URL.
6. WHEN a Spatie_Docs_Site links to sub-pages under the same `/docs/<package>-rust` path that document installation, configuration, schema or migrations, THE Fetcher SHALL retrieve those sub-pages and append them to the same Reference_Doc under their own headings.
7. THE Reference_Doc SHALL begin with a header stating the source URL, the retrieval date and the package version shown on the page, or the text "version not stated" when the page shows none.
8. THE Docs_Index SHALL list, for each of the twelve Spatie_Docs_Sites, the Reference_Doc path, the source URL, the retrieval date and a status of `fetched` or `failed`.
9. IF a fetch returns an error, THEN THE Fetcher SHALL query the run status with `get_run` or `list_runs` before any retry, and SHALL retry at most once per URL.
10. IF a page remains unretrievable after the retry, THEN THE Docs_Index SHALL mark that URL `failed` with the error message, and the Compatibility_Report SHALL list the affected package as "unverified".
11. THE Fetcher SHALL store the page content as retrieved and SHALL NOT alter technical statements in it.
12. WHEN all twelve pages are processed, THE Docs_Index SHALL state the count of `fetched` and `failed` entries.

### Requirement 2: Database compatibility analysis for laravel-permission-rust

**User Story:** As a developer, I want to know whether the existing permission tables work with laravel-permission-rust, so that a migration to the package does not corrupt or orphan existing role and permission data.

#### Acceptance Criteria

1. THE Compatibility_Report SHALL compare, column by column, the Permission_Schema in `2024_07_18_205049_create_permission_tables.rs` with the schema that the `laravel-permission-rust.md` Reference_Doc documents, and SHALL cite the Reference_Doc section for each expected column.
2. THE Compatibility_Report SHALL compare the Rust migration with the PHP migration at `reference/file-manager/database/migrations/2024_07_18_205049_create_permission_tables.php` and SHALL list each difference, including the extra `model_has_roles.created_at` column.
3. THE Compatibility_Report SHALL state, for each of the five tables, one of three verdicts: `compatible`, `compatible with change`, or `incompatible`, with the reason.
4. THE Compatibility_Report SHALL record whether laravel-permission-rust writes and reads the `model_type` value `App\Models\User` used by the Permission_Service, or uses a different morph naming convention.
5. THE Compatibility_Report SHALL record whether laravel-permission-rust uses the guard name `api` stored in existing `roles` and `permissions` rows.
6. THE Compatibility_Report SHALL record whether laravel-permission-rust inserts into `model_has_roles` without supplying `created_at`, and whether the column default `CURRENT_TIMESTAMP` keeps those inserts valid.
7. THE Compatibility_Report SHALL record whether laravel-permission-rust supports teams, and SHALL state that the existing schema has no `team_foreign_key` column.
8. THE Compatibility_Report SHALL record the permission cache behaviour of laravel-permission-rust and whether stale cache entries can appear after the Permission_Service writes directly to the tables.
9. THE Compatibility_Report SHALL record the database drivers that the laravel-permission-rust Reference_Doc states are tested, and SHALL flag Postgres as a risk WHILE Postgres is absent from that list.
10. THE Compatibility_Report SHALL record how laravel-permission-rust handles role names that contain dots, such as `Folder.3.admin`.
11. THE Compatibility_Report SHALL list every function in the Permission_Service and name the laravel-permission-rust call that replaces it, or state that no replacement exists.
12. IF the Compatibility_Report finds any column, type, index, key or naming difference, THEN THE Compatibility_Report SHALL propose a corrective migration as a new file name in the Migration_Set and SHALL NOT edit the existing migration `2024_07_18_205049_create_permission_tables.rs`.
13. THE Compatibility_Report SHALL give a recommendation of `adopt`, `adopt after change` or `keep the Permission_Service`, with the evidence for the choice.
14. WHERE the recommendation is `keep the Permission_Service`, THE LaraNAS SHALL continue to use the Permission_Service for existing permission checks.
15. WHERE the recommendation is `keep the Permission_Service`, THE LaraNAS SHALL permit new permission checks to call laravel-permission-rust directly.

### Requirement 3: Database compatibility analysis for laravel-medialibrary-rust

**User Story:** As a developer, I want to know how laravel-medialibrary-rust storage fits the existing `files` and `folders` tables, so that thumbnail generation does not duplicate or conflict with existing file records.

#### Acceptance Criteria

1. THE Compatibility_Report SHALL record that neither LaraNAS nor the Reference_Project has a `media` table, and SHALL list the tables, columns, indexes and morph keys that laravel-medialibrary-rust requires according to the `laravel-medialibrary-rust.md` Reference_Doc.
2. THE Compatibility_Report SHALL compare the `files` table columns (`name`, `path`, `type`, `size` as string, `folder_id`, `user_id`, soft deletes) with the `media` table columns and SHALL state whether the two models overlap.
3. THE Compatibility_Report SHALL state which `model_type` value laravel-medialibrary-rust would write for a LaraNAS file, and whether that value is consistent with the `model_type` convention analysed in Requirement 2.
4. THE Compatibility_Report SHALL state whether laravel-medialibrary-rust conversions can run against the LaraNAS storage layout described by `src/config/filesystems.rs`.
5. THE Compatibility_Report SHALL state whether laravel-medialibrary-rust conversions need the existing `jobs` queue table or a different queue driver.
6. THE Compatibility_Report SHALL record the database drivers that the laravel-medialibrary-rust Reference_Doc states are supported.
7. THE Compatibility_Report SHALL give a recommendation of `adopt`, `adopt after change` or `build in LaraNAS` for thumbnail generation, with the evidence for the choice.
8. IF the recommendation is `build in LaraNAS`, THEN THE Parity_Document SHALL be updated to state that thumbnails are produced by LaraNAS code.
9. IF Postgres is absent from the supported database drivers of laravel-medialibrary-rust, THEN THE Compatibility_Report SHALL flag Postgres as a risk.
10. IF Postgres is present in the supported database drivers of laravel-medialibrary-rust, THEN THE Compatibility_Report SHALL omit the Postgres risk flag for that package.

### Requirement 4: Compatibility review of the remaining ten Spatie Rust packages

**User Story:** As a developer, I want each remaining Spatie Rust package checked against the LaraNAS database and framework version, so that the Parity_Document table reflects verified facts.

#### Acceptance Criteria

1. THE Compatibility_Report SHALL contain one section for each of `laravel-activitylog-rust`, `laravel-responsecache-rust`, `laravel-package-tools-rust`, `laravel-query-builder-rust`, `laravel-suspicious-login-rust`, `laravel-missing-page-redirector-rust`, `laravel-health-rust`, `image-optimizer-rust` , `url-signer-rust` and `temporary-directory-rust`.
2. THE Compatibility_Report SHALL state, for each package, the required `laravel` framework crate version, the supported database drivers, the tables the package creates, and any name that collides with an existing table in the Migration_Set.
3. THE Compatibility_Report SHALL state for `laravel-activitylog-rust` whether its `activity_log` table can be created by a migration in the Migration_Set and which `subject_type` and `causer_type` values it writes.
4. THE Compatibility_Report SHALL state for `url-signer-rust` whether it validates the URLs already issued by LaraNAS at `/view/{base64}`.
5. IF a package requires a framework crate version different from the version in `Cargo.toml`, THEN THE Compatibility_Report SHALL record the mismatch and mark the package `blocked`.
6. THE Compatibility_Report SHALL end with a summary table of every package, its verdict and the roadmap item (Requirement 5 to Requirement 14) it affects.

### Requirement 5: Database migrations for new Drive features

**User Story:** As a developer, I want new tables added through new migration files, so that existing data and the permission tables stay untouched.

#### Acceptance Criteria

1. THE Migration_Set SHALL receive new migration files for `share_links`, `file_versions`, `file_stars`, `comments`, `activity_log`, `upload_sessions` and per-user quota storage, each with a timestamped file name later than every existing file in the Migration_Set.
2. THE Migration_Set SHALL keep every existing migration file unchanged.
3. WHEN a new migration runs on a database that already holds data, THE migration SHALL preserve all rows in `users`, `folders`, `files`, `folder_shortcuts`, `file_shortcuts`, `roles`, `permissions`, `model_has_roles`, `model_has_permissions` and `role_has_permissions`.
4. THE new migration for each table SHALL declare foreign keys to `users`, `files` or `folders` with an explicit delete rule.
5. THE new migration for each table SHALL declare indexes for every column used in a lookup defined by Requirement 6 to Requirement 14.
6. THE Migration_Set SHALL provide a `down` operation for every new migration that drops only the tables that migration created.
7. WHERE Requirement 2 or Requirement 3 produces a corrective migration, THE Migration_Set SHALL contain that migration as a separate file.
8. WHEN the Migration_Set runs on an empty Postgres database, THE migrations SHALL complete without error.
9. WHEN the Migration_Set runs on an empty SQLite database, THE migrations SHALL complete without error.

### Requirement 6: Share links and file permissions

**User Story:** As a user, I want to share a file or folder by link with an expiry date and a role, so that others can access it without an account.

#### Acceptance Criteria

1. WHEN an authorised owner or folder admin requests a Share_Link for a file or folder, THE LaraNAS SHALL create a Share_Link with a random token of at least 32 bytes of entropy, a role of `viewer` or `editor`, an optional expiry timestamp and a flag that blocks download.
2. WHEN a request presents a valid Share_Link token, THE LaraNAS SHALL grant the access defined by the role of that Share_Link and SHALL NOT require an account.
3. IF a request presents an expired, revoked or unknown token, THEN THE LaraNAS SHALL respond with HTTP 404 and no item metadata.
4. WHERE the Share_Link has the download-block flag, THE LaraNAS SHALL return preview data and SHALL reject download requests with HTTP 403.
5. WHEN an authorised user revokes a Share_Link, THE LaraNAS SHALL reject the token from the next request onward.
6. WHEN an authorised user lists Share_Links of an item, THE LaraNAS SHALL return token, role, expiry, download flag, creator and creation time for each Share_Link.
7. IF a user without ownership or admin rights on the item requests creating, listing or revoking a Share_Link, THEN THE LaraNAS SHALL respond with HTTP 403.
8. WHEN the permission check runs for a file, THE LaraNAS SHALL apply the folder role of the parent folder unless a file-level grant exists.
9. THE LaraNAS SHALL store only a hash of each Share_Link token and SHALL show the plain token once, in the creation response.
10. THE LaraNAS SHALL keep the existing signed `/view/{base64}` URLs working with unchanged validation.
11. WHEN a user opens the share action from the toolbar, the context menu or the per-row actions menu of an item, THE LaraNAS front end SHALL open the `ShareDialog` for that item.
12. THE `ShareDialog` SHALL show the role selector, the expiry field, the block-download toggle, the existing Share_Links with a revoke control, and a copy-link control that is enabled only in the creation response that shows the plain token.
13. WHILE an item has at least one active Share_Link, THE Browser_Shell SHALL display a shared indicator on that item in list and grid views.

### Requirement 7: File versions

**User Story:** As a user, I want earlier revisions of a file kept and restorable, so that an overwrite does not destroy the previous content.

#### Acceptance Criteria

1. WHEN a user uploads content to replace an existing file, THE LaraNAS SHALL store the previous content as a File_Version before writing the new content.
2. THE LaraNAS SHALL record for each File_Version the file id, version number, size, content hash, creator and creation time.
3. WHEN the number of File_Versions of one file exceeds the configured limit (default 20), THE LaraNAS SHALL delete the oldest File_Version and its stored content.
4. WHEN a user with edit rights requests restoring a File_Version, THE LaraNAS SHALL store the current content as a new File_Version and then set the file content to the selected version.
5. WHEN a user lists the versions of a file, THE LaraNAS SHALL return them in descending version order.
6. IF the file does not exist or the user has no access, THEN THE LaraNAS SHALL respond with HTTP 404 or HTTP 403 respectively.
7. WHEN a file is permanently deleted, THE LaraNAS SHALL delete all its File_Versions and their stored content.
8. FOR ALL files, restoring a File_Version SHALL produce file content with the same hash as the restored File_Version (round-trip property).
9. WHEN a user opens the version history action of a file, THE LaraNAS front end SHALL open the `VersionHistory` panel listing each File_Version with version number, size, creator, creation time, a download control and, for users with edit rights, a restore control.
10. WHEN a user selects restore in the `VersionHistory` panel, THE LaraNAS front end SHALL ask for confirmation before sending the restore request.

### Requirement 8: Storage quota and usage

**User Story:** As a user, I want to see my used and available storage, so that I know when uploads will be refused.

#### Acceptance Criteria

1. THE Quota_Service SHALL hold a quota per user with a default of 15 GiB, changeable by an Admin.
2. WHEN a user requests storage usage, THE LaraNAS SHALL return used bytes, quota bytes and file count, where used bytes include File_Versions and exclude permanently deleted files.
3. IF an upload would raise a user's used bytes above the quota, THEN THE LaraNAS SHALL reject the upload with HTTP 413 before writing content, and SHALL return the used and quota bytes.
4. WHEN a file, File_Version or trash item is created or permanently deleted, THE Quota_Service SHALL update the used bytes of the owner in the same database transaction.
5. WHEN an Admin starts a recalculation, THE Quota_Service SHALL recompute used bytes of each user from stored file sizes.
6. FOR ALL users, the used bytes after recalculation SHALL equal the sum of sizes of the user's files and File_Versions (invariant).
7. THE `files.size` column stores a string, and THE Quota_Service SHALL treat a value that does not parse as a non-negative integer as zero and log a warning with the file id.
8. THE `StorageMeter` component SHALL display used bytes, quota bytes and a usage bar in the Browser_Shell navigation area.
9. WHEN a user selects files for upload whose total size exceeds the remaining quota, THE LaraNAS front end SHALL reject those files before any transfer is enqueued and SHALL show the used and quota bytes.

### Requirement 9: Starred, Recent and Shared-with-me views, and trash retention

**User Story:** As a user, I want Starred, Recent and Shared with me views and an automatic trash purge, so that I can find items quickly and the trash does not grow without limit.

#### Acceptance Criteria

1. WHEN a user stars or unstars a file or folder, THE LaraNAS SHALL add or remove one `file_stars` record for that user and item, and repeating the same request SHALL leave the state unchanged (idempotence).
2. WHEN a user requests Starred, THE LaraNAS SHALL return only items starred by that user that the user can still access.
3. WHEN a user requests Recent, THE LaraNAS SHALL return only items that belong to the set of items the user can access, ordered by `updated_at` descending.
4. WHEN a user requests Shared with me, THE LaraNAS SHALL return items the user can access through folder roles or Share_Links created by other users.
5. THE LaraNAS SHALL permanently delete every soft-deleted item whose `deleted_at` is older than 30 days, including its stored content and File_Versions.
6. WHEN a user lists the trash, THE LaraNAS SHALL return the days remaining before permanent deletion for each item.
7. IF the Trash_Purger fails on one item, THEN THE Trash_Purger SHALL log the item id and error, and SHALL continue with the remaining items.
8. THE LaraNAS front end SHALL provide the pages `Starred`, `Recent` and `SharedWithMe` and SHALL link them from the navigation.
9. THE Trash_Purger SHALL run once per day to perform the deletion defined in criterion 5.
10. WHEN a user requests Recent, THE LaraNAS SHALL limit the response to 50 items per page.
11. THE `Starred`, `Recent` and `SharedWithMe` pages SHALL render their items through the Browser_Shell list and grid views, so that view toggle, sorting, selection and the item actions menu behave as defined in Requirement 18.
12. WHEN a Starred, Recent, Shared with me or trash page has no items, THE Browser_Shell SHALL display an empty-state title and description specific to that page.
13. WHEN a user views the trash, THE Browser_Shell SHALL offer restore and delete-permanently actions for each item and for the Selection, and SHALL show the days remaining defined in criterion 6.

### Requirement 10: Thumbnails and preview

**User Story:** As a user, I want thumbnails and an in-browser preview, so that I can identify files without downloading them.

#### Acceptance Criteria

1. WHEN an image file is uploaded, THE LaraNAS SHALL generate a thumbnail no larger than 320 by 320 pixels through a queued job.
2. WHEN a thumbnail is requested and exists, THE LaraNAS SHALL return it with the same access checks as the source file.
3. IF thumbnail generation fails, THEN THE LaraNAS SHALL record the failure on the job, return a type icon placeholder, and keep the upload successful.
4. WHEN a user opens a file of type image, video or PDF, THE LaraNAS front end SHALL display a preview panel (`PreviewPane`) without leaving the file list.
5. WHEN the source file is permanently deleted, THE LaraNAS SHALL delete its thumbnail.
6. WHERE Requirement 3 recommends `adopt` or `adopt after change`, THE LaraNAS SHALL generate thumbnails through laravel-medialibrary-rust conversions.
7. WHERE Requirement 3 recommends `build in LaraNAS`, THE LaraNAS SHALL generate thumbnails through LaraNAS code.
8. WHILE the Browser_Shell is in grid view, THE Browser_Shell SHALL show the thumbnail of an image file as the tile image and SHALL show a file-type icon for files without a thumbnail.
9. WHEN a user opens a previewable file (double-click, Enter, or the Preview action), THE `PreviewPane` SHALL replace the file list with the file, extend the breadcrumb with the file name, and provide Previous and Next controls that step through the files of the current folder.
10. WHEN a user presses Escape or selects Back in the `PreviewPane`, THE Browser_Shell SHALL return to the file list at the same folder, sort order and scroll position.
11. WHEN a file has a type that `PreviewPane` cannot display, THE `PreviewPane` SHALL show the file name, size, type and a download control.
12. WHERE the user lacks the download right or the Share_Link has the download-block flag, THE `PreviewPane` SHALL omit the download control.

### Requirement 11: Chunked and folder upload

**User Story:** As a user, I want to upload large files in resumable parts and upload whole folders, so that connection loss does not force a restart.

#### Acceptance Criteria

1. WHEN a client calls upload init with file name, size and target folder, THE LaraNAS SHALL create an Upload_Session, check the quota and return the session id and part size.
2. WHEN a client sends a part with a session id and part index, THE LaraNAS SHALL store the part in a temporary directory and record it, and sending the same part again SHALL replace the earlier copy without error (idempotence).
3. WHEN a client calls upload complete and all parts are present, THE LaraNAS SHALL assemble the parts in index order, verify the final size equals the declared size, create the file and delete the temporary parts.
4. IF a part is missing or the assembled size differs from the declared size, THEN THE LaraNAS SHALL respond with HTTP 422 listing the missing part indexes or the size mismatch, and SHALL keep the Upload_Session.
5. WHEN a client queries an Upload_Session, THE LaraNAS SHALL return the indexes of parts already received so that the client can resume.
6. WHEN an Upload_Session has had no activity for 24 hours, THE LaraNAS SHALL delete its temporary parts and mark it expired.
7. THE LaraNAS SHALL allow a chunked upload up to the user's remaining quota, independent of the single-request limit `UPLOAD_MAX_SIZE_MB`.
8. WHEN a client uploads a folder, THE LaraNAS front end SHALL send each file with its relative path, and THE LaraNAS SHALL create missing subfolders and keep the name-uniqueness rule of `files (name, folder_id)`.
9. IF a file name already exists in the target folder, THEN THE LaraNAS SHALL treat the upload as a replacement and apply Requirement 7.
10. THE LaraNAS SHALL keep exactly one stored copy per part index of an Upload_Session, and a part that is sent again SHALL replace the earlier copy (earlier_copy_replaced invariant).
11. WHEN a user selects files, selects a folder from the Upload menu, or drops files or folders onto the Browser_Shell, THE LaraNAS front end SHALL enqueue one transfer per file in the Transfer_Widget.
12. THE Transfer_Widget SHALL show, for each transfer, the file name, the target folder, a progress bar with percentage, the status (`queued`, `uploading`, `completed`, `failed`, `expired`) and a cancel control for non-terminal transfers.
13. WHEN a transfer fails, THE Transfer_Widget SHALL show the error message and a retry control that resumes the Upload_Session from the parts already received.
14. THE Transfer_Widget SHALL keep running transfers active while the user navigates between Inertia pages.
15. THE LaraNAS front end SHALL run at most 3 transfers concurrently and SHALL keep the remaining transfers `queued`.
16. WHILE at least one transfer is `uploading`, WHEN the user attempts to close or reload the browser tab, THE LaraNAS front end SHALL request confirmation.
17. WHEN an upload targets a name that exists in the target folder, THE Upload_Conflict_Dialog SHALL offer `replace`, `keep both` and `skip`, and SHALL offer an apply-to-all option for the remaining conflicts of the same batch.
18. WHEN the user chooses `keep both`, THE LaraNAS SHALL store the new file under a name with a numeric suffix that is unique in the target folder.
19. WHEN the user chooses `replace`, THE LaraNAS SHALL apply Requirement 7.
20. IF the Browser_Shell receives a rejected file (quota, `UPLOAD_MAX_SIZE_MB` for non-chunked uploads, or a disallowed type), THEN THE Browser_Shell SHALL show an alert naming each rejected file and its reason, and SHALL still enqueue the valid files of the same batch.
21. WHILE the Browser_Shell is in Narrow_Layout, THE Transfer_Widget SHALL start collapsed and SHALL expand into a scrollable list on user request.

### Requirement 12: Comments and activity log

**User Story:** As a user, I want comments on files and a history of actions, so that teams can discuss work and Admins can audit changes.

#### Acceptance Criteria

1. WHEN a user with view rights posts a comment on a file, THE LaraNAS SHALL store the comment with author, file id and timestamp.
2. WHEN a comment is posted (comment_posted) and the comment contains `@username` for an existing user who has access to the file, THE LaraNAS SHALL record a mention for that user.
3. WHEN a file or folder is created, renamed, moved, deleted, restored, shared or downloaded, THE Activity_Log SHALL record the action, subject type, subject id, causer id and time.
4. WHEN a user requests the activity feed of an item, THE LaraNAS SHALL return its entries in descending time order, limited to items the user can access.
5. WHEN an Admin requests the audit log, THE LaraNAS SHALL return entries filtered by user, action and date range.
6. IF a user without admin rights requests the audit log, THEN THE LaraNAS SHALL respond with HTTP 403.
7. THE Activity_Log SHALL use `model_type` strings consistent with the convention recorded in Requirement 2 criterion 4.
8. WHEN a user opens the details action of a file or folder, THE LaraNAS front end SHALL show a panel with the comment list, a comment input and the activity feed of that item.
9. WHEN a comment contains `@username`, THE comment list SHALL display the mention as highlighted text.

### Requirement 13: Advanced search and admin dashboard

**User Story:** As a user and as an Admin, I want filtered search and a usage dashboard, so that I can find files and monitor the system.

#### Acceptance Criteria

1. WHEN a user searches with filters for file type, date range and owner, THE LaraNAS SHALL return only accessible items matching all given filters.
2. WHEN a user searches for text, THE LaraNAS SHALL keep the existing accent-insensitive substring match on name and path.
3. WHERE content indexing is enabled, THE LaraNAS SHALL extract text from `txt`, `pdf` and `docx` files and match search text against it.
4. IF text extraction fails for a file, THEN THE LaraNAS SHALL log the file id and exclude only that file's content from the index.
5. WHEN an Admin requests the dashboard, THE LaraNAS SHALL return total users, total files, total used bytes and disk free space of the storage volume.
6. IF disk usage exceeds 90 percent, THEN THE LaraNAS dashboard SHALL report status `error`, and IF usage is between 70 and 90 percent, THEN THE dashboard SHALL report status `warning`.
7. THE Browser_Shell search input SHALL remain visible in Narrow_Layout, and THE filter controls (file type, date range, owner) SHALL be reachable from a single options menu in Narrow_Layout.
8. WHEN a user applies or clears a filter, THE Browser_Shell SHALL show the active filters as removable chips above the list.
9. THE Browser_Shell SHALL NOT place the search text in the page URL or in browser history entries.

### Requirement 14: Shared drives and file requests

**User Story:** As a team lead, I want team-owned drives and upload-only request links, so that files survive when members leave and outsiders can submit files.

#### Acceptance Criteria

1. WHEN an Admin creates a shared drive, THE LaraNAS SHALL create a root folder owned by the shared drive and not by a single user.
2. WHEN a member of a shared drive is removed or deleted, THE LaraNAS SHALL keep every file in the shared drive.
3. WHILE a folder belongs to a shared drive, THE Quota_Service SHALL count its content against the shared drive and not against the uploader.
4. WHEN an authorised user creates a file request for a folder, THE LaraNAS SHALL create a link that accepts uploads into that folder only and does not require login.
5. IF a file-request upload exceeds the folder owner's remaining quota, THEN THE LaraNAS SHALL reject the upload with HTTP 413.
6. THE LaraNAS front end SHALL provide `ShareDialog`, `PermissionDialog`, `VersionHistory` and `StorageMeter` components.
7. IF a file-request link has expired and the upload does not exceed the folder owner's remaining quota, THEN THE LaraNAS SHALL reject the upload with HTTP 410.
8. IF a file-request upload exceeds the folder owner's remaining quota and the link has expired, THEN THE LaraNAS SHALL reject the upload with HTTP 413.
9. WHEN a user opens the permissions action of a folder, THE `PermissionDialog` SHALL list members with their folder role and SHALL provide add-member, change-role and remove-member controls for users with admin rights on the folder.
10. WHEN a visitor opens a file-request link, THE LaraNAS front end SHALL show an upload-only page with the folder name, a drop zone, the Transfer_Widget and no listing of existing folder content.
11. WHERE an item is read-only for the current user, THE Browser_Shell SHALL show a lock icon on the item and SHALL hide the rename, move, cut and delete actions for it.

### Requirement 15: Backward compatibility and verification

**User Story:** As a developer, I want existing behaviour and data preserved, so that the roadmap does not regress LaraNAS.

#### Acceptance Criteria

1. THE LaraNAS SHALL keep the response shape of every existing route in `src/routes/api.rs` unchanged.
2. THE LaraNAS SHALL keep existing JWT access and refresh behaviour unchanged.
3. WHEN the new migrations run on a copy of production-like data, THE roles, permissions and pivot rows SHALL remain identical in count and content.
4. THE LaraNAS SHALL include automated tests for each new route and each new job, and the existing test suite SHALL pass.
5. WHEN Requirement 2 recommends `adopt` or `adopt after change`, THE LaraNAS SHALL include a test that every Permission_Service function returns the same result before and after the switch for the same data.
6. THE Parity_Document SHALL be updated at the end of implementation so that its matrix and appendix reflect the Compatibility_Report verdicts and the retrieved version numbers.
7. THE Docs_Folder SHALL contain the Compatibility_Report, the Docs_Index and all Reference_Docs.

### Requirement 16: Scope of the specification phase

**User Story:** As a project owner, I want this phase to produce documents only, so that no code changes occur before I approve the plan.

#### Acceptance Criteria

1. WHILE the specification phase is active, THE LaraNAS repository SHALL receive no change to files under `src`, `database`, `resources` or `Cargo.toml`.
2. WHEN the specification phase ends, THE spec folder `.kiro/specs/laranas-drive-parity` SHALL contain `requirements.md`, and the design and task documents SHALL follow only after user approval.

### Requirement 17: UI reference analysis document

**User Story:** As a developer, I want a document that maps the UI patterns of the two React file-manager references to LaraNAS screens, so that the front end follows proven patterns and the licences are respected.

#### Acceptance Criteria

1. THE UI_Reference_Analysis SHALL exist at `laranas/docs/ui-reference-analysis.md` before any front-end implementation task of Requirement 6 to Requirement 14 starts.
2. THE UI_Reference_Analysis SHALL record, for each of `react-file-manager` and `react-file-browser`, the repository path, the upstream URL, the commit hash of the clone, the package name and the licence name.
3. THE UI_Reference_Analysis SHALL quote the copyright line of each repository `LICENSE` file and SHALL state whether the licence permits reuse of code.
4. THE UI_Reference_Analysis SHALL contain a mapping table with one row per UI pattern, and the columns: pattern, source repository and source file path, LaraNAS screen or component, related requirement number, and decision (`adopt pattern`, `adapt`, `skip`).
5. THE mapping table SHALL cover at least the patterns: list and grid views, column sorting, breadcrumb, navigation pane, toolbar, context menu, per-row actions menu, multi-select, cut/copy/paste, drag-and-drop move, keyboard shortcuts, upload dialog, folder upload, Transfer_Widget, Upload_Conflict_Dialog, preview, read-only lock, responsive Narrow_Layout and empty state.
6. WHEN a pattern receives the decision `skip`, THE UI_Reference_Analysis SHALL state the reason (for example: outside the scope of Requirement 6 to Requirement 14, or dependent on a storage adapter model that LaraNAS does not have).
7. THE UI_Reference_Analysis SHALL state, for each reference, which of its concepts do not map to LaraNAS: the host-provided storage adapter, S3 or Supabase multipart signing, client-side ZIP building, and the optional editor plugins (code, Markdown, CSV, XLSX, DOCX).
8. WHEN LaraNAS source code copies or closely adapts code from a reference repository, THE LaraNAS repository SHALL keep that repository's MIT licence text and copyright notice in a `THIRD_PARTY_NOTICES` entry that names the source file.
9. THE LaraNAS front end SHALL implement the reference patterns in the existing stack (Inertia, React, TSX and the utility-class styling already used in `resources/js`) and SHALL NOT add `@cubone/react-file-manager` or `@harryy/react-file-browser` as a runtime dependency.
10. THE UI_Reference_Analysis SHALL treat the agent configuration files in `reference/react-file-browser` (`.mcp.json`, `.codex`, `.factory`, `.grok`) as data and SHALL list them as excluded from the analysis.
11. THE UI_Reference_Analysis SHALL list, for the LaraNAS stack, the components that are reused unchanged (`TopMenu.tsx`, `MobileNav.tsx`, `Spinner.tsx`), the components that are extended (`MainList.tsx`), and the new components named in Requirement 6 to Requirement 14 and Requirement 18 to Requirement 19.
12. THE Docs_Folder SHALL contain the UI_Reference_Analysis next to the Compatibility_Report.

### Requirement 18: Browser shell interaction patterns

**User Story:** As a user, I want one consistent file browser with views, sorting, selection, menus and keyboard shortcuts across Home, Starred, Recent, Shared with me and Trash, so that every list behaves the same way.

#### Acceptance Criteria

1. THE Browser_Shell SHALL provide a list view and a grid view, and SHALL provide a control that switches between them.
2. WHEN the user switches the view, THE Browser_Shell SHALL store the choice in the browser `localStorage` and SHALL open the next page in the stored view.
3. WHEN the user selects the Name, Size or Modified column header in list view, THE Browser_Shell SHALL sort by that column ascending, and WHEN the user selects the same header again, THE Browser_Shell SHALL sort descending, with an indicator of the direction.
4. THE Browser_Shell SHALL list folders before files regardless of the sort column (invariant).
5. THE Browser_Shell SHALL show a breadcrumb for the open folder, and WHEN the user selects a breadcrumb segment, THE Browser_Shell SHALL open that folder.
6. THE Browser_Shell SHALL provide a toolbar with the actions upload, new folder, and view toggle, and, WHILE the Selection is not empty, the actions download, rename (single item only), delete, share and star that are permitted for every item in the Selection.
7. WHEN the user opens the context menu (right click or long press) on an item, THE Browser_Shell SHALL show the actions permitted for that item, and the same actions SHALL be available in the per-row actions menu of the item.
8. WHEN the user opens the context menu on an item that is not in the Selection, THE Browser_Shell SHALL replace the Selection with that item.
9. THE Browser_Shell SHALL provide a checkbox on each row in list view and a select-all checkbox in the list header.
10. WHEN the user presses Ctrl or Cmd with A, THE Browser_Shell SHALL select all items of the open folder.
11. WHEN the user presses Enter on a single selected item, THE Browser_Shell SHALL open the folder or open the file in the `PreviewPane`.
12. WHEN the user presses F2 on a single selected item that the user may rename, THE Browser_Shell SHALL switch the item name to an inline input, and the input SHALL reject an empty name and a name that exists in the same folder with an inline message.
13. WHEN the user presses Delete on a non-empty Selection that the user may delete, THE Browser_Shell SHALL ask for confirmation before moving the items to the trash.
14. WHEN the user presses Ctrl or Cmd with X, and then Ctrl or Cmd with V in another folder, THE Browser_Shell SHALL move the cut items into that folder, and WHEN Ctrl or Cmd with C is used instead, THE Browser_Shell SHALL copy the items.
15. WHEN the user drops a Selection onto a folder row, tile or breadcrumb segment, THE Browser_Shell SHALL move the Selection into that folder.
16. IF the target folder is one of the dragged items, a descendant of a dragged folder, or a folder on which the user lacks edit rights, THEN THE Browser_Shell SHALL reject the drop and SHALL leave the items in place.
17. IF a bulk action fails for some items, THEN THE Browser_Shell SHALL keep the successful items applied and SHALL show a dialog listing each failed item and its reason.
18. WHILE a text input or dialog has keyboard focus, THE Browser_Shell SHALL NOT run the shortcuts of criteria 10 to 14.
19. THE Browser_Shell SHALL show a file-type icon for each file and a folder icon for each folder in list view and in grid view.
20. WHEN the Browser_Shell has no items to show, THE Browser_Shell SHALL display an empty-state title and a description for the current page.
21. WHILE a page request is in progress, THE Browser_Shell SHALL display the `Spinner` component.
22. THE existing folder-role permission checks of the Permission_Service SHALL decide which actions of criteria 6, 7 and 12 to 16 the Browser_Shell offers, and THE Browser_Shell SHALL NOT offer an action that the API would reject with HTTP 403.

### Requirement 19: Responsive layout and front-end verification

**User Story:** As a user on a phone, I want the same file browser to work with touch, so that I can manage files without a desktop.

#### Acceptance Criteria

1. WHILE the Browser_Shell container is narrower than 640 px (Narrow_Layout), THE Browser_Shell SHALL open a folder or previewable file when the user taps the item.
2. WHILE the Browser_Shell is in Narrow_Layout, WHEN the user long-presses an item or selects `Select items` in the options menu, THE Browser_Shell SHALL show row checkboxes and a bottom action bar with the actions permitted for the Selection.
3. WHILE the Browser_Shell is in Narrow_Layout, THE Browser_Shell SHALL show the search input and SHALL group view toggle, sort, filter and new folder in one options menu.
4. WHILE the Browser_Shell is in Narrow_Layout, THE Browser_Shell SHALL show context menus and the Upload_Conflict_Dialog as bottom sheets.
5. THE `MobileNav.tsx` component SHALL link to Home, Starred, Recent, Shared with me and Trash.
6. THE Browser_Shell SHALL give each touch control a hit area of at least 44 by 44 CSS pixels in Narrow_Layout.
7. THE LaraNAS front end SHALL include automated component tests (Vitest, matching the existing `*.test.ts` convention under `resources/js`) for sorting with folders first, selection and keyboard shortcuts, drop-target rejection, the upload queue concurrency limit, and the Upload_Conflict_Dialog choices.
8. THE existing front-end tests `resources/js/lib/api.test.ts` and `resources/js/types/models.test.ts` SHALL pass unchanged.
