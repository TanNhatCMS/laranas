/** Local types for admission, conflicts, bulk, filters and preview navigation (task 18.3). */

export interface CandidateFile {
    name: string;
    size: number;
    /** MIME type, may be empty. */
    type: string;
}

export type RejectionReason = 'type_not_allowed' | 'exceeds_single_limit' | 'exceeds_quota';

export interface RejectedFile<T extends CandidateFile = CandidateFile> {
    file: T;
    reason: RejectionReason;
}

export interface AdmissionResult<T extends CandidateFile = CandidateFile> {
    accepted: T[];
    rejected: RejectedFile<T>[];
}

export type ConflictAction = 'replace' | 'keep_both' | 'skip';

export interface ConflictDecision {
    action: ConflictAction;
    /** When true, every remaining conflict of the batch receives this action. */
    applyToAll?: boolean;
}

export interface BatchFile {
    name: string;
}

export interface EnqueuedUpload<T extends BatchFile = BatchFile> {
    file: T;
    /** Name the upload is sent under. */
    name: string;
    /** True when the upload replaces the existing file (new version). */
    replace: boolean;
}

export interface ConflictResolution<T extends BatchFile = BatchFile> {
    enqueue: EnqueuedUpload<T>[];
    skipped: T[];
}

export interface BulkItemResult {
    id: number | string;
    name?: string;
    ok: boolean;
    reason?: string;
}

export interface BulkFailure {
    id: number | string;
    name?: string;
    reason: string;
}

export interface BulkSummary {
    applied: BulkItemResult[];
    failures: BulkFailure[];
}

export type CommentSegment =
    | { kind: 'text'; text: string }
    | { kind: 'mention'; text: string; username: string };

export interface BrowserFilters {
    type?: string;
    dateFrom?: string;
    dateTo?: string;
    owner?: string;
}

export type FilterKey = 'type' | 'date' | 'owner';

export interface FilterChip {
    key: FilterKey;
    label: string;
}

export interface PreviewFile {
    id: number | string;
}
