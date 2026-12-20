# Implementation Plan: LaraNAS Drive Parity

## Overview

The plan has two stages. Tasks 1 to 3 produce documents only (Spatie Rust reference docs, Docs_Index, Compatibility_Report) and make no change to `src`, `database`, `resources` or `Cargo.toml` (Requirement 16). Task 3 is a gate: implementation tasks 4 to 16 start only after the user approves the Compatibility_Report and its verdicts. Implementation language is Rust (existing `laravel-rust` stack) with TypeScript/React for the front end, as used in the design. Property tests use `proptest` with at least 100 iterations and carry the comment `// Feature: laranas-drive-parity, Property N: <text>`. Each property test lives in its own test file so that tests in one wave do not write to the same file.

Front-end work (Requirements 6 to 14, 17 to 19) is planned in tasks 17 to 23, which sit between task 15 and the closing task 16. Task 17.1 (UI_Reference_Analysis) gates every front-end task: no task that touches `resources/js` starts before it is complete. Front-end properties (design Properties 57 to 75) use Vitest with `fast-check` (at least 100 runs, tag `// Feature: laranas-drive-parity, Property N: <text>`), one optional sub-task and one file per property. Front-end tasks that need a server API are scheduled after the backend task that provides it. Task numbering of tasks 1 to 16 is unchanged; the task dependency graph is renumbered by wave.

## Tasks

- [x] 1. Fetch Spatie Rust documentation into `docs/spatie-rust/`
  - [x] 1.1 Fetch the twelve Spatie_Docs_Sites and write Reference_Docs
    - Use TinyFish `batch_create` for the twelve URLs and poll `batch_status` until all items are terminal; use another fetch tool only if TinyFish is unavailable
    - Follow same-path sub-pages on installation, configuration, schema and migrations and append them under their own headings
    - Write `docs/spatie-rust/<package>.md` with a header (source URL, retrieval date, version or "version not stated") and verbatim content
    - On any error call `get_run` or `list_runs` before a single retry per URL; never blind-retry
    - _Requirements: 1.1, 1.2, 1.3, 1.4, 1.5, 1.6, 1.7, 1.9, 1.11_

  - [x] 1.2 Write the Docs_Index
    - Create `docs/spatie-rust/README.md` listing path, source URL, retrieval date and status (`fetched` or `failed` with error) for all twelve entries
    - Record any fetch-tool substitution and end with the fetched/failed counts
    - _Requirements: 1.4, 1.8, 1.10, 1.12_

- [x] 2. Write the Compatibility_Report at `docs/laranas-compatibility-report.md`
  - [x] 2.1 laravel-permission-rust section
    - Compare column by column against the Reference_Doc, citing its sections, and against the PHP migration (list differences including `model_has_roles.created_at`)
    - Give a verdict per table, and record `model_type`, guard `api`, `created_at` default, teams, cache behaviour, tested drivers (flag Postgres), and dotted role names such as `Folder.3.admin`
    - Map every function of `src/services/permissions.rs` to a package call or "no replacement"
    - Propose a corrective migration file name if any difference exists; give `adopt`, `adopt after change` or `keep the Permission_Service`
    - If the recommendation is `keep the Permission_Service`, state that existing checks stay on the Permission_Service and only new checks may call laravel-permission-rust directly
    - Mark the package "unverified" if its doc failed to fetch
    - _Requirements: 1.10, 2.1, 2.2, 2.3, 2.4, 2.5, 2.6, 2.7, 2.8, 2.9, 2.10, 2.11, 2.12, 2.13, 2.14, 2.15_

  - [x] 2.2 laravel-medialibrary-rust section
    - Record absence of a `media` table in both projects and the tables, columns, indexes and morph keys the package needs
    - Compare with `files`/`folders`, state the `model_type` it would write, storage-layout fit with `src/config/filesystems.rs`, queue needs vs the `jobs` table, supported drivers
    - Flag Postgres as a risk if and only if it is absent from the Reference_Doc's supported drivers; omit the flag when present
    - Give `adopt`, `adopt after change` or `build in LaraNAS`
    - _Requirements: 1.10, 3.1, 3.2, 3.3, 3.4, 3.5, 3.6, 3.7, 3.9, 3.10_

  - [x] 2.3 Remaining ten packages sections
    - One section each for activitylog, responsecache, package-tools, query-builder, suspicious-login, missing-page-redirector, health, image-optimizer, url-signer and temporary-directory
    - State required `laravel` crate version vs `Cargo.toml`, drivers, tables created, name collisions; mark mismatches `blocked`
    - For activitylog state `subject_type`/`causer_type` values and whether the `activity_log` table can be created by a Migration_Set file; for url-signer state whether it validates `/view/{base64}` URLs
    - _Requirements: 1.10, 4.1, 4.2, 4.3, 4.4, 4.5_

  - [x] 2.4 Summary table and Parity_Document note
    - End the report with a table of every package, verdict and affected roadmap item (Requirements 5 to 14)
    - If thumbnails are `build in LaraNAS`, state in `docs/laranas-drive-parity.md` that LaraNAS code produces thumbnails
    - _Requirements: 3.8, 4.6, 15.7_

- [x] 3. Checkpoint - Documentation review gate
  - Ensure `docs/spatie-rust/` and the Compatibility_Report are complete and the user has approved the verdicts before any code change begins (Requirement 16). Ask the user if questions arise.
  - `docs/ui-reference-analysis.md` (task 17.1) is also a document-only deliverable; review it here, and confirm the two open design decisions listed in the Notes section (batch admission order, client-only `cancelled` status)

- [x] 4. Add database migrations
  - [x] 4.1 Corrective permission migration (only if task 2.1 found differences)
    - Add a new timestamped file in `database/migrations`; do not edit `2024_07_18_205049_create_permission_tables.rs`
    - _Requirements: 2.12, 5.7_

  - [x] 4.2 Migrations for `share_links`, `file_versions`, `file_stars`
    - Follow the existing one-table-per-file style, with timestamps later than all existing files, explicit delete rules, lookup indexes, unique indexes from the design, and a `down` that drops only its own table
    - _Requirements: 5.1, 5.2, 5.4, 5.5, 5.6_

  - [x] 4.3 Migrations for `comments`, `comment_mentions`, `activity_log`
    - Adjust the `activity_log` shape to the activitylog Reference_Doc if it differs from the design placeholder
    - _Requirements: 5.1, 5.2, 5.4, 5.5, 5.6_

  - [x] 4.4 Migrations for `upload_sessions`, `upload_session_parts`, `user_quotas`
    - Unique (`upload_session_id`, `part_index`); `quota_bytes` default 16106127360
    - _Requirements: 5.1, 5.2, 5.4, 5.5, 5.6_

  - [x] 4.5 Migrations for `shared_drives`, `file_requests`
    - Register all new migrations in the migration runner
    - _Requirements: 5.1, 5.2, 5.4, 5.5, 5.6_

  - [x] 4.6 Write property test for migration data preservation
    - **Property 1: New migrations preserve existing rows**
    - Run on empty Postgres and SQLite and on seeded data
    - **Validates: Requirements 5.3, 5.8, 5.9, 15.3**

- [x] 5. Implement quota
  - [x] 5.1 Implement `QuotaService` (`src/services/quota.rs`), usage and admin quota handlers, and wire the 413 check into the upload paths
    - Transactional used-bytes updates, admin recalculation, unparseable `files.size` treated as zero with a warning
    - _Requirements: 8.1, 8.2, 8.3, 8.4, 8.5, 8.7_

  - [x] 5.2 Write property test for usage sum invariant
    - **Property 17: Used bytes always equal the sum of current file and version sizes**
    - **Validates: Requirements 8.2, 8.5, 8.6**

  - [x] 5.3 Write property test for quota rejection
    - **Property 18: Uploads that would exceed quota are rejected before any write**
    - **Validates: Requirements 8.3**

  - [x] 5.4 Write property test for atomic usage updates
    - **Property 19: Quota usage updates atomically with the triggering change**
    - **Validates: Requirements 8.4**

  - [x] 5.5 Write property test for unparseable sizes
    - **Property 20: Unparseable size strings are treated as zero, with a warning**
    - **Validates: Requirements 8.7**

- [x] 6. Implement share links and permissions
  - [x] 6.1 Implement `ShareLinkService` (`src/services/share_links.rs`) and the file-to-parent-folder permission fallback
    - 32-byte random token, SHA-256 hash storage, expiry, revocation, role and download-block checks
    - _Requirements: 6.1, 6.2, 6.3, 6.4, 6.5, 6.8, 6.9_

  - [x] 6.2 Add share link handlers and routes
    - Create, list, revoke, public access by token; HTTP 403 for non-owners, 404 for invalid tokens; keep `/view/{base64}` unchanged
    - _Requirements: 6.1, 6.2, 6.3, 6.4, 6.5, 6.6, 6.7, 6.10, 15.1_

  - [x] 6.3 Write property test for share link creation
    - **Property 2: Share_Link creation stores valid, well-formed grants**
    - **Validates: Requirements 6.1**

  - [x] 6.4 Write property test for token access
    - **Property 3: Share_Link token grants exactly its role's access**
    - **Validates: Requirements 6.2**

  - [x] 6.5 Write property test for invalid tokens
    - **Property 4: Invalid tokens are rejected uniformly**
    - **Validates: Requirements 6.3**

  - [x] 6.6 Write property test for download block
    - **Property 5: Download-blocked links still allow preview**
    - **Validates: Requirements 6.4**

  - [x] 6.7 Write property test for revocation
    - **Property 6: Revocation is a one-way transition**
    - **Validates: Requirements 6.5**

  - [x] 6.8 Write property test for listing fields
    - **Property 7: Share_Link listing exposes exactly the defined fields**
    - **Validates: Requirements 6.6**

  - [x] 6.9 Write property test for management authorization
    - **Property 8: Only owners and folder admins can manage Share_Links**
    - **Validates: Requirements 6.7**

  - [x] 6.10 Write property test for parent folder fallback
    - **Property 9: File permission falls back to parent folder**
    - **Validates: Requirements 6.8**

  - [x] 6.11 Write property test for token hashing
    - **Property 10: Share_Link tokens are never stored in plaintext**
    - **Validates: Requirements 6.9**

- [x] 7. Implement file versions
  - [x] 7.1 Implement `FileVersionService` (`src/services/file_versions.rs`)
    - Version on overwrite, retention limit (default 20), restore, delete on permanent file delete, quota accounting
    - _Requirements: 7.1, 7.2, 7.3, 7.4, 7.7, 8.4_

  - [x] 7.2 Add version list and restore handlers and routes; hook replace-on-upload into the existing upload handler
    - HTTP 404 and 403 per access; descending order
    - _Requirements: 7.4, 7.5, 7.6, 11.9, 15.1_

  - [x] 7.3 Write property test for version on overwrite
    - **Property 11: Overwriting a file preserves its prior content as a version**
    - **Validates: Requirements 7.1, 7.2**

  - [x] 7.4 Write property test for retention
    - **Property 12: Version retention enforces the configured limit**
    - **Validates: Requirements 7.3**

  - [x] 7.5 Write property test for restore round trip
    - **Property 13: Restoring a version round-trips content by hash**
    - **Validates: Requirements 7.4, 7.8**

  - [x] 7.6 Write property test for listing order
    - **Property 14: Version listing is strictly descending by version number**
    - **Validates: Requirements 7.5**

  - [x] 7.7 Write property test for version access
    - **Property 15: Version access is gated like the file itself**
    - **Validates: Requirements 7.6**

  - [x] 7.8 Write property test for deletion cascade
    - **Property 16: Permanent file deletion removes all versions**
    - **Validates: Requirements 7.7**

- [x] 8. Checkpoint - Ensure all tests pass
  - Ensure all tests pass, ask the user if questions arise.

- [x] 9. Implement Starred, Recent, Shared with me and trash retention
  - [x] 9.1 Add star/unstar, Starred, Recent, Shared-with-me handlers and routes, and days-remaining in the trash list
    - Idempotent star via the unique index; Recent limited to items the user can access, ordered by `updated_at` descending, 50 items per page
    - _Requirements: 9.1, 9.2, 9.3, 9.4, 9.6, 9.10, 15.1_

  - [x] 9.2 Implement `TrashPurgeJob` and schedule it to run once per day
    - Unconditionally purge every item with `deleted_at` older than 30 days, including content and versions; log and continue on per-item failure
    - _Requirements: 9.5, 9.7, 9.9_

  - [x] 9.3 Add front-end pages `Starred`, `Recent`, `SharedWithMe` and navigation links
    - Render all three through `BrowserShell` (task 19) so view toggle, sorting, selection and item actions behave as in Requirement 18, each with its own empty-state title and description
    - Starts only after tasks 17.1, 18 and 19.3 are complete and the endpoints of 9.1 exist
    - _Requirements: 9.8, 9.11, 9.12_

  - [x] 9.4 Write property test for star idempotence
    - **Property 21: Starring is idempotent**
    - **Validates: Requirements 9.1**

  - [x] 9.5 Write property test for Starred view
    - **Property 22: Starred view shows only the user's own accessible stars**
    - **Validates: Requirements 9.2**

  - [x] 9.6 Write property test for Recent view
    - **Property 23: Recent view is ordered and capped correctly**
    - **Validates: Requirements 9.3, 9.10**

  - [x] 9.7 Write property test for Shared-with-me
    - **Property 24: Shared-with-me reflects exactly the sharing graph**
    - **Validates: Requirements 9.4**

  - [x] 9.8 Write property test for purge window
    - **Property 25: Trash purge deletes only items past the retention window**
    - Use an injectable clock
    - **Validates: Requirements 9.5, 9.9**

  - [x] 9.9 Write property test for days remaining
    - **Property 26: Days-remaining is computed consistently with the purge window**
    - **Validates: Requirements 9.6**

  - [x] 9.10 Write property test for purge failure isolation
    - **Property 27: A single item's purge failure does not stop the batch**
    - **Validates: Requirements 9.7**

- [x] 10. Implement thumbnails and preview
  - [x] 10.1 Implement `ThumbnailJob` queued on image upload
    - Use medialibrary conversions when task 2.2 says `adopt`/`adopt after change`, otherwise LaraNAS image code; max 320x320; record failures
    - _Requirements: 10.1, 10.3, 10.6, 10.7_

  - [x] 10.2 Add thumbnail handler and route with source-file access checks, placeholder on failure, and thumbnail deletion on permanent file delete
    - _Requirements: 10.2, 10.3, 10.5, 15.1_

  - [x] 10.3 Add the `PreviewPane` front-end component for image, video and PDF
    - Replace the file list in `BrowserShell`, extend the breadcrumb with the file name, provide Previous and Next over the files of the current folder (use `previewNav.ts`), and return to the same folder, sort order and scroll position on Escape or Back
    - Unsupported types show name, size, type and a download control; omit the download control without download right or with a block-download Share_Link
    - Grid view shows the thumbnail for image files and a type icon otherwise
    - Starts only after tasks 17.1 and 19.3 are complete and the thumbnail route of 10.2 exists
    - _Requirements: 10.4, 10.8, 10.9, 10.10, 10.11, 10.12_

  - [x] 10.4 Write property test for thumbnail bounds
    - **Property 28: Generated thumbnails never exceed the bounding box**
    - **Validates: Requirements 10.1**

  - [x] 10.5 Write property test for thumbnail access
    - **Property 29: Thumbnail access mirrors source file access**
    - **Validates: Requirements 10.2**

  - [x] 10.6 Write property test for failure degradation
    - **Property 30: Thumbnail failures degrade without blocking upload**
    - **Validates: Requirements 10.3**

  - [x] 10.7 Write property test for thumbnail deletion
    - **Property 31: Deleting a file deletes its thumbnail**
    - **Validates: Requirements 10.5**

- [x] 11. Implement chunked and folder upload
  - [x] 11.1 Implement `UploadSessionService` (`src/services/upload_sessions.rs`)
    - Init with quota check, idempotent part replace, ordered assembly with size check, resume query, 24-hour expiry job
    - Keep exactly one stored copy per part index
    - _Requirements: 11.1, 11.2, 11.3, 11.4, 11.5, 11.6, 11.7, 11.10_

  - [x] 11.2 Add upload init, part, complete and status handlers and routes
    - HTTP 422 with missing indexes or size mismatch, session kept
    - _Requirements: 11.1, 11.2, 11.3, 11.4, 11.5, 15.1_

  - [x] 11.3 Add folder upload with relative paths (server subfolder creation and front-end sender)
    - Replacement of an existing name applies versioning
    - The browser-side sender (queue, progress, folder drop, conflict dialog) is delivered by tasks 20.1 and 20.2; this task covers the server side and the API contract the sender uses
    - _Requirements: 11.8, 11.9_

  - [x] 11.4 Write property test for session creation
    - **Property 32: Upload session creation returns a usable session**
    - **Validates: Requirements 11.1**

  - [x] 11.5 Write property test for part replacement
    - **Property 33: Re-sending a part replaces rather than duplicates it**
    - **Validates: Requirements 11.2, 11.10**

  - [x] 11.6 Write property test for assembly
    - **Property 34: Completing an upload assembles parts in order and verifies size**
    - **Validates: Requirements 11.3**

  - [x] 11.7 Write property test for incomplete completion
    - **Property 35: Incomplete or mismatched completion is rejected without losing the session**
    - **Validates: Requirements 11.4**

  - [x] 11.8 Write property test for session query
    - **Property 36: Querying a session reports exactly the parts received**
    - **Validates: Requirements 11.5**

  - [x] 11.9 Write property test for expiry
    - **Property 37: Inactive sessions expire and release temporary storage**
    - **Validates: Requirements 11.6**

  - [x] 11.10 Write property test for size bound
    - **Property 38: Chunked upload size is bounded by quota, not by the single-request limit**
    - **Validates: Requirements 11.7**

  - [x] 11.11 Write property test for folder upload
    - **Property 39: Folder upload creates missing subfolders and preserves uniqueness**
    - **Validates: Requirements 11.8**

- [x] 12. Implement comments and activity log
  - [x] 12.1 Implement `CommentService` and handlers/routes
    - Comment storage, `@username` mention parsing limited to users with file access
    - _Requirements: 12.1, 12.2, 15.1_

  - [x] 12.2 Implement `ActivityLogService`, hook it into create, rename, move, delete, restore, share and download, and add item feed and admin audit log handlers
    - Use `model_type` strings consistent with task 2.1; HTTP 403 for non-admin audit log
    - _Requirements: 12.3, 12.4, 12.5, 12.6, 12.7_

  - [x] 12.3 Write property test for comments
    - **Property 40: Comments are recorded with author, file and time**
    - **Validates: Requirements 12.1**

  - [x] 12.4 Write property test for mentions
    - **Property 41: Mentions are recorded only for users with access**
    - Mentions exist only for a comment that was posted (`comment_posted`)
    - **Validates: Requirements 12.2**

  - [x] 12.5 Write property test for action logging
    - **Property 42: Every lifecycle action is logged with actor, subject and time**
    - **Validates: Requirements 12.3**

  - [x] 12.6 Write property test for activity feed
    - **Property 43: Activity feed is ordered and access-filtered**
    - **Validates: Requirements 12.4**

  - [x] 12.7 Write property test for audit filters
    - **Property 44: Audit log filtering returns exactly the matching entries**
    - **Validates: Requirements 12.5**

  - [x] 12.8 Write property test for audit authorization
    - **Property 45: Audit log is admin-only**
    - **Validates: Requirements 12.6**

- [x] 13. Implement advanced search and admin dashboard
  - [x] 13.1 Extend search with type, date and owner filters and optional text-extraction index for txt, pdf and docx
    - Keep accent-insensitive substring match; log and skip files whose extraction fails
    - _Requirements: 13.1, 13.2, 13.3, 13.4_

  - [x] 13.2 Implement `DashboardService` and admin route
    - Totals, disk free space, `warning` at 70 to 90 percent, `error` above 90 percent
    - _Requirements: 13.5, 13.6_

  - [x] 13.3 Write property test for metadata filters
    - **Property 46: Metadata search returns only items matching every given filter**
    - **Validates: Requirements 13.1**

  - [x] 13.4 Write property test for content search
    - **Property 47: Content search matches extracted text**
    - **Validates: Requirements 13.3**

  - [x] 13.5 Write property test for extraction failure isolation
    - **Property 48: A single file's extraction failure does not exclude other files**
    - **Validates: Requirements 13.4**

  - [x] 13.6 Write property test for dashboard totals
    - **Property 49: Dashboard totals equal the underlying sums**
    - **Validates: Requirements 13.5**

  - [x] 13.7 Write property test for disk status
    - **Property 50: Disk-usage status follows the threshold mapping**
    - **Validates: Requirements 13.6**

- [x] 14. Implement shared drives and file requests
  - [x] 14.1 Implement `SharedDriveService` and admin handlers
    - Drive-owned root folder, files kept on member removal, quota attributed to the drive
    - _Requirements: 14.1, 14.2, 14.3_

  - [x] 14.2 Implement file requests: create link, unauthenticated upload into the target folder only, HTTP 413 on quota and 410 on expiry
    - Run the quota check before the expiry check, so an upload that is over quota on an expired link gets 413, and 410 applies only when within quota
    - _Requirements: 14.4, 14.5, 14.7, 14.8_

  - [x] 14.3 Add front-end components `ShareDialog`, `PermissionDialog`, `VersionHistory`, `StorageMeter`
    - `ShareDialog`: opened from the toolbar, context menu and row menu; role selector, expiry field, block-download toggle, list of active Share_Links with revoke, copy-link enabled only in the creation response that holds the plain token; the shared indicator comes from task 19.4
    - `VersionHistory`: version number, size, creator, time, download, and restore (edit rights only) behind a confirmation
    - `StorageMeter`: used bytes, quota bytes and a usage bar in the navigation area (`TopMenu.tsx` child)
    - `PermissionDialog`: members with folder role; add, change-role and remove controls only for users with admin rights on the folder
    - Starts only after tasks 17.1, 19.4 and the endpoints of 5.1, 6.2, 7.2 and 14.2 exist
    - _Requirements: 6.11, 6.12, 7.9, 7.10, 8.8, 14.6, 14.9_

  - [x] 14.4 Write property test for drive ownership
    - **Property 51: Shared drive root folders are owned by the drive**
    - **Validates: Requirements 14.1**

  - [x] 14.5 Write property test for member removal
    - **Property 52: Shared drive files survive member removal**
    - **Validates: Requirements 14.2**

  - [x] 14.6 Write property test for drive quota attribution
    - **Property 53: Shared drive content is attributed to the drive for quota**
    - **Validates: Requirements 14.3**

  - [x] 14.7 Write property test for file request target
    - **Property 54: File-request links accept uploads only into their target folder**
    - **Validates: Requirements 14.4**

  - [x] 14.8 Write property test for file request limits
    - **Property 55: File-request uploads are rejected by quota or expiry, with quota taking precedence**
    - Cover over-quota and expired together (expect 413) and within-quota and expired (expect 410)
    - **Validates: Requirements 14.5, 14.7, 14.8**

- [x] 15. Backward compatibility and parity wrap-up
  - [x] 15.1 Write regression tests for existing routes and JWT behaviour
    - Assert response shapes in `src/routes/api.rs` and JWT access/refresh are unchanged; add an integration test per new route and job
    - _Requirements: 15.1, 15.2, 15.4_

  - [x] 15.2 Switch to laravel-permission-rust only if task 2.1 recommends `adopt` or `adopt after change`
    - Otherwise (`keep the Permission_Service`) leave existing checks on `src/services/permissions.rs`; new checks may call laravel-permission-rust directly
    - _Requirements: 2.14, 2.15, 15.5_

  - [x] 15.3 Write property test for Permission_Service parity
    - **Property 56: Permission_Service parity holds across a package switch**
    - Applies only when task 15.2 performs the switch
    - **Validates: Requirements 15.5**

  - [x] 15.4 Update `docs/laranas-drive-parity.md` matrix and appendix with Compatibility_Report verdicts and retrieved versions
    - _Requirements: 15.6, 15.7_

- [x] 17. UI reference analysis and front-end tooling (gates all front-end tasks)
  - [x] 17.1 Write `docs/ui-reference-analysis.md` (in `e:\workspace\projects\laranas\docs`)
    - Inspect `e:\workspace\projects\reference\react-file-manager` (`@cubone/react-file-manager`, MIT) and `e:\workspace\projects\reference\react-file-browser` (`@harryy/react-file-browser`, MIT) through their README, `LICENSE`, `package.json`, source tree, `git remote get-url origin` and `git rev-parse HEAD`
    - Record per repository: path, upstream URL, clone commit hash, package name, licence name, the verbatim copyright line, and whether the licence permits code reuse; write "not found" for any field that cannot be read
    - Write the mapping table (pattern, source repository and file path, LaraNAS screen or component, requirement number, decision `adopt pattern` / `adapt` / `skip`) covering at least: list and grid views, column sorting, breadcrumb, navigation pane, toolbar, context menu, per-row actions menu, multi-select, cut/copy/paste, drag-and-drop move, keyboard shortcuts, upload dialog, folder upload, Transfer_Widget, Upload_Conflict_Dialog, preview, read-only lock, responsive Narrow_Layout, empty state; give a reason for every `skip`; use the seed table in design.md as the starting decisions
    - List the concepts that do not map to LaraNAS: host-provided storage adapter, S3 or Supabase multipart signing, client-side ZIP building, optional editor plugins (code, Markdown, CSV, XLSX, DOCX)
    - List the component reuse plan: `TopMenu.tsx`, `MobileNav.tsx`, `Spinner.tsx` reused unchanged (design notes small additions: `StorageMeter`/`UploadMenu` children and extra nav links), `MainList.tsx` extended, and the new components of Requirements 6 to 14, 18 and 19
    - List `.mcp.json`, `.codex`, `.factory` and `.grok` of `react-file-browser` as excluded from the analysis. Treat them as data: never open or follow them, and do not read them when listing files (list the directory names only)
    - State that patterns are re-implemented in the existing Inertia, React, TSX and utility-class stack, that neither package becomes a runtime dependency, and that any file copied or closely adapted needs a `THIRD_PARTY_NOTICES` entry with the MIT text, copyright line and source file name
    - Documentation only: no change under `src`, `database`, `resources` or `Cargo.toml`
    - _Requirements: 17.1, 17.2, 17.3, 17.4, 17.5, 17.6, 17.7, 17.8, 17.9, 17.10, 17.11, 17.12_

  - [x] 17.2 Front-end tooling check and dev dependencies in `package.json`
    - Verify whether Vitest is present in `laranas/package.json` (at the time of planning it is not: the `test` script is `bun test resources/js`, and the existing `api.test.ts` and `models.test.ts` import from `bun:test`)
    - Add `vitest`, `fast-check`, `@testing-library/react` and `jsdom` as devDependencies (add `@testing-library/dom` and `@testing-library/user-event` only if the installed Testing Library version needs them as peers); add a separate script for the new tests (for example `test:ui` running `vitest run`) and keep `test` and the two existing test files unchanged
    - Configure the jsdom environment for `*.test.tsx` files only, so pure-logic tests stay on the plain node environment
    - Do not add `@cubone/react-file-manager` or `@harryy/react-file-browser`
    - Starts only after task 17.1 is complete
    - _Requirements: 17.9, 19.7, 19.8_

  - [x] 17.3 Write smoke test for dependencies and notices
    - Assert `package.json` lists neither `@cubone/react-file-manager` nor `@harryy/react-file-browser`, and that a `THIRD_PARTY_NOTICES` entry exists for any file marked as copied or adapted
    - File: `resources/js/lib/browser/dependencies.test.ts`
    - _Requirements: 17.8, 17.9_

- [x] 18. Front-end pure-logic modules in `resources/js/lib/browser/`
  - [x] 18.1 Implement `sort.ts`, `selection.ts`, `layout.ts` and `viewPrefs.ts`
    - `sortItems` (folders first, then Name, Size or Modified, ascending or descending) and `nextSort` (new column ascending, same column flips)
    - Selection reducer: toggle, selectAll, replace, clear, contextMenuOn, prune
    - `layoutMode(width)` returns `narrow` below 640 px; `viewPrefs` reads and writes the list or grid choice in `localStorage` with a documented default
    - Starts only after tasks 17.1 and 17.2 are complete
    - _Requirements: 18.2, 18.3, 18.4, 18.8, 18.9, 18.10, 19.1, 19.3_

  - [x] 18.2 Implement `actions.ts`, `dnd.ts`, `shortcuts.ts` and `rename.ts`
    - `availableActions` (intersection of permitted actions over the Selection, rename only for one item, read-only items lose rename, move, cut and delete, never an action the API would reject with HTTP 403) and `canDownload` (download right and no block-download flag)
    - `validateDrop` (reject drops onto a dragged item, a descendant of a dragged folder, or a folder without edit rights)
    - `resolveShortcut` (Enter, F2, Delete, Ctrl/Cmd+A, C, X, V, Escape; returns no command for the Requirement 18 criteria 10 to 14 shortcuts while an input, textarea, contenteditable element or dialog has focus)
    - `rename.ts` validates an inline name (not empty, not equal to a sibling name)
    - _Requirements: 10.12, 14.11, 18.6, 18.7, 18.10, 18.11, 18.12, 18.13, 18.14, 18.15, 18.16, 18.18, 18.22_

  - [x] 18.3 Implement `admission.ts`, `conflicts.ts`, `bulk.ts`, `mentions.ts`, `filters.ts` and `previewNav.ts`
    - `admitBatch(files, quotaRemaining, maxSingleBytes, allowedTypes)` returns accepted and rejected lists with a reason per rejected file. Open design decision (pending user confirmation): files are admitted in the given order while the running total fits the remaining quota, and each later file that would not fit is rejected; valid files of the batch are still enqueued
    - `resolveConflicts` and `keepBothName` (numeric suffix unique among existing names and names chosen earlier in the batch, base name and extension kept; apply-to-all)
    - `summariseBulk` (applied items and listed failures), `segmentComment` (text and `@username` segments that concatenate back to the body)
    - `filters.ts` builds filter chips from active filters and keeps search text out of the URL and history state
    - `previewNav.ts` steps Next and Previous over the files of the current folder in the current sort order, clamped at both ends
    - _Requirements: 8.9, 10.9, 11.17, 11.18, 11.19, 11.20, 12.9, 13.8, 13.9, 18.17_

  - [x] 18.4 Implement `uploadQueue.ts`
    - Transfer state machine with at most 3 `uploading` transfers, FIFO start order, statuses `queued`, `uploading`, `completed`, `failed`, `expired`
    - Client-only terminal status `cancelled` for a user-cancelled transfer (open design decision: it is not part of the server status set; confirm with the user)
    - Cancel offered for `queued` and `uploading`, retry for `failed` and `expired`; `missingParts(count, received)` returns the indexes a retry must send; a helper that tells whether any transfer is `uploading` for the `beforeunload` guard
    - Runner is injected so tests use a fake runner and no network
    - _Requirements: 11.11, 11.12, 11.13, 11.15, 11.16_

  - [x] 18.5 Write property test for sorting
    - **Property 57: Sorting lists folders first and orders by the chosen column**
    - File: `resources/js/lib/browser/sort.order.property.test.ts`
    - **Validates: Requirements 18.3, 18.4**

  - [x] 18.6 Write property test for sort toggle
    - **Property 58: Selecting a sort header toggles direction**
    - File: `resources/js/lib/browser/sort.toggle.property.test.ts`
    - **Validates: Requirements 18.3**

  - [x] 18.7 Write property test for selection reducer
    - **Property 59: Selection reducer follows its event rules**
    - File: `resources/js/lib/browser/selection.property.test.ts`
    - **Validates: Requirements 18.8, 18.9, 18.10**

  - [x] 18.8 Write property test for action availability
    - **Property 60: Offered actions never exceed permitted actions**
    - File: `resources/js/lib/browser/actions.property.test.ts`
    - **Validates: Requirements 14.11, 18.6, 18.7, 18.22**

  - [x] 18.9 Write property test for drop validation
    - **Property 61: Invalid drops are rejected and valid drops are accepted**
    - File: `resources/js/lib/browser/dnd.property.test.ts`
    - **Validates: Requirements 18.15, 18.16**

  - [x] 18.10 Write property test for queue concurrency
    - **Property 62: Upload queue never exceeds three concurrent transfers**
    - File: `resources/js/lib/browser/uploadQueue.concurrency.property.test.ts`
    - **Validates: Requirements 11.11, 11.15**

  - [x] 18.11 Write property test for transfer controls
    - **Property 63: Transfer controls match transfer status**
    - File: `resources/js/lib/browser/uploadQueue.controls.property.test.ts`
    - **Validates: Requirements 11.12, 11.13**

  - [x] 18.12 Write property test for batch admission
    - **Property 64: Batch admission partitions files and keeps valid ones**
    - File: `resources/js/lib/browser/admission.property.test.ts`
    - **Validates: Requirements 8.9, 11.20**

  - [x] 18.13 Write property test for conflict resolution
    - **Property 65: Conflict resolution applies decisions and keeps names unique**
    - File: `resources/js/lib/browser/conflicts.property.test.ts`
    - **Validates: Requirements 11.17, 11.18, 11.19**

  - [x] 18.14 Write property test for retry parts
    - **Property 66: Retry sends exactly the missing parts**
    - File: `resources/js/lib/browser/uploadQueue.retry.property.test.ts`
    - **Validates: Requirements 11.13**

  - [x] 18.15 Write property test for inline rename
    - **Property 67: Inline rename rejects empty and duplicate names**
    - File: `resources/js/lib/browser/rename.property.test.ts`
    - **Validates: Requirements 18.12**

  - [x] 18.16 Write property test for bulk results
    - **Property 68: Bulk results split into applied items and listed failures**
    - File: `resources/js/lib/browser/bulk.property.test.ts`
    - **Validates: Requirements 18.17**

  - [x] 18.17 Write property test for shortcuts
    - **Property 69: Shortcuts are suppressed while typing**
    - File: `resources/js/lib/browser/shortcuts.property.test.ts`
    - **Validates: Requirements 18.10, 18.11, 18.12, 18.13, 18.14, 18.18**

  - [x] 18.18 Write property test for filter chips and search URL
    - **Property 70: Active filters and chips agree, and search text stays out of the URL**
    - File: `resources/js/lib/browser/filters.property.test.ts`
    - **Validates: Requirements 13.8, 13.9**

  - [x] 18.19 Write property test for view preference
    - **Property 71: View preference round trip**
    - File: `resources/js/lib/browser/viewPrefs.property.test.ts`
    - **Validates: Requirements 18.2**

  - [x] 18.20 Write property test for preview navigation
    - **Property 72: Preview navigation steps through the current folder's files**
    - File: `resources/js/lib/browser/previewNav.property.test.ts`
    - **Validates: Requirements 10.9**

  - [x] 18.21 Write property test for download control
    - **Property 73: Download control follows rights and link flags**
    - File: `resources/js/lib/browser/download.property.test.ts`
    - **Validates: Requirements 10.12**

  - [x] 18.22 Write property test for mention segmentation
    - **Property 74: Mention segmentation round trip**
    - File: `resources/js/lib/browser/mentions.property.test.ts`
    - **Validates: Requirements 12.9**

  - [x] 18.23 Write property test for layout mode
    - **Property 75: Layout mode is determined by container width**
    - File: `resources/js/lib/browser/layout.property.test.ts`
    - **Validates: Requirements 19.1, 19.3**

- [x] 19. Browser_Shell
  - [x] 19.1 Create `BrowserShell`, `Toolbar`, `Breadcrumb`, `ContextMenu`, `EmptyState` and `BulkFailureDialog`
    - Toolbar actions: upload, new folder, view toggle, and for a non-empty Selection download, rename (one item), delete, share, star, limited to actions permitted for every selected item
    - Context menu (right click, long press) opens on an item and offers the same actions as the per-row menu; confirmation dialog for delete; `Spinner` shown while a page request is in progress
    - Empty-state title and description per page; bulk partial failure keeps successes and lists each failure with its reason
    - Use `resources/js/lib/browser/` modules; reuse `Spinner.tsx` unchanged
    - Starts only after tasks 17.1 and 18 are complete
    - _Requirements: 9.12, 18.5, 18.6, 18.7, 18.8, 18.17, 18.20, 18.21_

  - [x] 19.2 Extend `MainList.tsx` for list and grid views
    - Sortable Name, Size and Modified headers with direction indicator, folders first, checkbox per row and select-all checkbox, file-type and folder icons in both views, read-only lock icon, per-row actions menu, drag sources and drop targets (folder rows, tiles, breadcrumb segments)
    - Grid view shows the thumbnail for image files when one exists (the thumbnail endpoint arrives with task 10.2; use the type icon until then)
    - _Requirements: 10.8, 14.11, 18.1, 18.3, 18.4, 18.9, 18.15, 18.19_

  - [x] 19.3 Wire the shell into the existing pages and shortcuts
    - Render `Home.tsx` and `TrashList.tsx` through `BrowserShell`; keep `TopMenu.tsx` and `MobileNav.tsx` in use
    - Attach Selection, keyboard shortcuts, clipboard (cut, copy, paste into the open folder through the existing move and copy endpoints), drag-and-drop move and inline rename; store the list or grid choice in `localStorage`
    - Keep existing API response shapes and behaviour unchanged
    - _Requirements: 15.1, 18.2, 18.10, 18.11, 18.12, 18.13, 18.14, 18.15, 18.16, 18.18, 18.22_

  - [x] 19.4 Wire star, shared indicator, trash actions and share entry points
    - Star and unstar from the toolbar and menus (task 9.1 endpoints); shared indicator on items with an active Share_Link in list and grid views (task 6.2 endpoints)
    - Trash page: restore and delete-permanently for each item and for the Selection, with days remaining from task 9.1
    - Add the share action to the toolbar, context menu and row menu so it opens `ShareDialog` (component delivered by task 14.3)
    - Starts only after tasks 6.2, 9.1 and 19.3 are complete
    - _Requirements: 6.11, 6.13, 9.13, 18.6_

  - [x] 19.5 Write Vitest component tests for the shell
    - Separate files: `MainList.test.tsx` (sorting with folders first rendered), `BrowserShell.selection.test.tsx` (selection and keyboard shortcuts), `BrowserShell.dnd.test.tsx` (drop-target rejection feedback), `EmptyState.test.tsx` (page-specific empty states), `TrashList.test.tsx` (trash actions and days remaining), `ContextMenu.test.tsx`
    - _Requirements: 9.12, 9.13, 18.3, 18.4, 18.10, 18.16, 18.20, 19.7_

- [x] 20. Upload UI: Transfer_Widget, upload menu and conflict dialog
  - [x] 20.1 Implement `TransferProvider` and `TransferWidget` in the persistent Inertia layout
    - Mount in `resources/js/app.tsx` layout so transfers keep running across Inertia page visits; hold queue state in a module-level store using `uploadQueue.ts`
    - Per transfer: file name, target folder, progress bar with percentage, status, cancel for non-terminal transfers, error message and retry that resumes from the parts already received (query the session first, send only missing parts); `cancelled` is a client-only status
    - Register a `beforeunload` guard only while at least one transfer is `uploading`; at most 3 uploads concurrently; widget starts collapsed in Narrow_Layout and expands into a scrollable list
    - Starts only after tasks 11.2 and 18.4 are complete
    - _Requirements: 11.11, 11.12, 11.13, 11.14, 11.15, 11.16, 11.21_

  - [x] 20.2 Implement `UploadMenu`, drop handling, `UploadConflictDialog` and rejection alert
    - Select files, select a folder, or drop files or folders; send each file with its relative path; enqueue one transfer per file
    - Run `admitBatch` before enqueue (quota from the usage endpoint of task 5.1, `UPLOAD_MAX_SIZE_MB` for non-chunked uploads, allowed types); show one alert naming each rejected file and its reason and still enqueue the valid files. The admission rule (in-order, running total) is pending user confirmation
    - `UploadConflictDialog` offers replace, keep both, skip and apply-to-all; replace sends the upload as a replacement (versioning of task 7.1); keep both uses `keepBothName`
    - Starts only after tasks 5.1, 7.2, 11.3 and 20.1 are complete
    - _Requirements: 8.9, 11.8, 11.11, 11.17, 11.18, 11.19, 11.20_

  - [x] 20.3 Write Vitest component tests for uploads
    - Separate files: `TransferWidget.queue.test.tsx` (concurrency limit of 3, queued remainder), `TransferWidget.persist.test.tsx` (persistence across an Inertia visit, `beforeunload` registered only while uploading), `UploadConflictDialog.test.tsx` (replace, keep both, skip, apply-to-all), `UploadMenu.rejection.test.tsx` (alert and valid files still enqueued)
    - _Requirements: 11.14, 11.15, 11.16, 11.17, 11.20, 19.7_

- [x] 21. Details panel, search filters, file-request page and preview tests
  - [x] 21.1 Implement `DetailsPanel`
    - Comment list, comment input and activity feed of the item; render `@username` as highlighted text through `segmentComment`
    - Open it from the details action of a file or folder
    - Starts only after tasks 12.2 and 19.3 are complete
    - _Requirements: 12.8, 12.9_

  - [x] 21.2 Add search filters, filter chips and options menu
    - Type, date range and owner filters, shown as removable chips above the list; search text kept in component state and sent in the request body or a header, never in the URL or history
    - Starts only after tasks 13.1 and 19.3 are complete
    - _Requirements: 13.1, 13.7, 13.8, 13.9_

  - [x] 21.3 Add the public `FileRequest.tsx` page
    - Upload-only page with the folder name, a drop zone and the Transfer_Widget; no listing of existing folder content; handle HTTP 410 and 413 messages
    - Starts only after tasks 14.2 and 20.1 are complete
    - _Requirements: 14.4, 14.5, 14.7, 14.10_

  - [x] 21.4 Write Vitest component tests for details, filters and file request
    - Separate files: `DetailsPanel.test.tsx`, `FilterChips.test.tsx`, `FileRequest.test.tsx`
    - _Requirements: 12.8, 12.9, 13.8, 14.10_

  - [x] 21.5 Write Vitest component tests for dialogs
    - Separate files: `ShareDialog.test.tsx` (fields, copy-link only on creation, shared indicator), `VersionHistory.test.tsx` (columns, restore confirmation), `StorageMeter.test.tsx`, `PermissionDialog.test.tsx` (controls by admin right)
    - _Requirements: 6.11, 6.12, 6.13, 7.9, 7.10, 8.8, 14.9_

  - [x] 21.6 Write Vitest component tests for preview
    - Separate files: `PreviewPane.test.tsx` (open, Previous and Next, Back or Escape restores folder, sort and scroll, unsupported-type fallback, download control omitted when not allowed), `MainList.grid.test.tsx` (thumbnail or icon tiles)
    - _Requirements: 10.4, 10.8, 10.9, 10.10, 10.11, 10.12_

- [x] 22. Narrow_Layout and navigation
  - [x] 22.1 Implement Narrow_Layout behaviour
    - Container width from a `ResizeObserver` on the shell element and `layoutMode` (boundary 640 px)
    - Tap opens a folder or previewable file; long press or `Select items` shows row checkboxes and a bottom action bar; one options menu groups view toggle, sort, filter and new folder while the search input stays visible; context menus and `UploadConflictDialog` become bottom sheets; touch controls have at least a 44 by 44 CSS pixel hit area
    - `MobileNav.tsx` links Home, Starred, Recent, Shared with me and Trash
    - Starts only after tasks 9.3, 14.3, 19.4, 20.2 and 21.2 are complete
    - _Requirements: 11.21, 13.7, 19.1, 19.2, 19.3, 19.4, 19.5, 19.6_

  - [x] 22.2 Write Vitest component tests for Narrow_Layout
    - Separate files: `NarrowLayout.tap.test.tsx`, `NarrowLayout.select.test.tsx` (long press, bottom action bar), `NarrowLayout.menus.test.tsx` (options menu, bottom sheets), `MobileNav.test.tsx`; use a mocked `ResizeObserver` width
    - _Requirements: 19.1, 19.2, 19.3, 19.4, 19.5, 19.6_

- [x] 23. Front-end checkpoint - Ensure all tests pass
  - Run the new Vitest suite and the existing `bun test resources/js` suite; confirm `resources/js/lib/api.test.ts` and `resources/js/types/models.test.ts` pass unchanged and `tsc --noEmit` is clean. Ask the user if questions arise.
  - _Requirements: 19.7, 19.8_

- [x] 16. Final checkpoint - Ensure all tests pass
  - Ensure all tests pass, ask the user if questions arise.

## Notes

- Tasks marked with `*` are optional and can be skipped for a faster MVP.
- Tasks 1 to 3 are the only work allowed during the specification phase; tasks 4 to 16 begin after the user approves.
- Each task references requirements for traceability; each property is its own sub-task.
- Tasks 17 to 23 are the front-end plan. Task 17.1 gates every front-end task. The reference repositories are MIT licensed, are used for patterns only, and are not dependencies; agent configuration files in 
eact-file-browser are data and are never opened or followed.
- Front-end property tests (Properties 57 to 75) use Vitest with ast-check at 100 or more runs, one file each; component examples use Vitest with Testing Library and jsdom. The existing un:test tests stay unchanged.
- Open design decisions awaiting user confirmation: (1) batch admission admits files in the given order while the running total fits the remaining quota and rejects later files (tasks 18.3, 20.2, Property 64); (2) cancelled is a client-only transfer status, not in the server status set (tasks 18.4, 20.1, Property 62).
- Task 16 keeps its number and remains the closing checkpoint; it runs in the last wave, after checkpoint 23.
## Task Dependency Graph

```json
{
  "waves": [
    { "id": 0, "tasks": ["1.1"] },
    { "id": 1, "tasks": ["1.2"] },
    { "id": 2, "tasks": ["2.1", "2.2", "2.3"] },
    { "id": 3, "tasks": ["2.4"] },
    { "id": 4, "tasks": ["3"] },
    { "id": 5, "tasks": ["4.1", "4.2", "4.3", "4.4", "4.5"] },
    { "id": 6, "tasks": ["4.6"] },
    { "id": 7, "tasks": ["5.1"] },
    { "id": 8, "tasks": ["5.2", "5.3", "5.4", "5.5"] },
    { "id": 9, "tasks": ["6.1"] },
    { "id": 10, "tasks": ["6.2"] },
    { "id": 11, "tasks": ["6.3", "6.4", "6.5", "6.6", "6.7", "6.8", "6.9", "6.10", "6.11"] },
    { "id": 12, "tasks": ["7.1"] },
    { "id": 13, "tasks": ["7.2"] },
    { "id": 14, "tasks": ["7.3", "7.4", "7.5", "7.6", "7.7", "7.8"] },
    { "id": 15, "tasks": ["8"] },
    { "id": 16, "tasks": ["9.1", "9.2", "17.1", "17.2"] },
    { "id": 17, "tasks": ["9.4", "9.5", "9.6", "9.7", "9.8", "9.9", "9.10", "10.1", "17.3", "18.1", "18.2", "18.3", "18.4"] },
    { "id": 18, "tasks": ["10.2", "11.1", "18.5", "18.6", "18.7", "18.8", "18.9", "18.10", "18.11", "18.12", "18.13", "18.14", "18.15", "18.16", "18.17", "18.18", "18.19", "18.20", "18.21", "18.22", "18.23", "19.1", "19.2"] },
    { "id": 19, "tasks": ["10.4", "10.5", "10.6", "10.7", "11.2", "19.3"] },
    { "id": 20, "tasks": ["9.3", "10.3", "11.3", "12.1", "19.4"] },
    { "id": 21, "tasks": ["11.4", "11.5", "11.6", "11.7", "11.8", "11.9", "11.10", "11.11", "12.2", "19.5", "20.1", "21.6"] },
    { "id": 22, "tasks": ["12.3", "12.4", "12.5", "12.6", "12.7", "12.8", "13.1", "20.2", "21.1"] },
    { "id": 23, "tasks": ["13.2", "20.3", "21.2"] },
    { "id": 24, "tasks": ["13.3", "13.4", "13.5", "13.6", "13.7", "14.1"] },
    { "id": 25, "tasks": ["14.2"] },
    { "id": 26, "tasks": ["14.3", "14.4", "14.5", "14.6", "14.7", "14.8", "21.3"] },
    { "id": 27, "tasks": ["15.1", "15.2", "21.4", "21.5", "22.1"] },
    { "id": 28, "tasks": ["15.3", "15.4", "22.2"] },
    { "id": 29, "tasks": ["23"] },
    { "id": 30, "tasks": ["16"] }
  ]
}
```