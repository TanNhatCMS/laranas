/**
 * Pure helpers for the upload entry points: building candidates from a file picker or a drop,
 * describing rejections and picking out the files that can conflict with existing names
 * (Requirements 11.8, 11.17 to 11.20, 8.9). No React here.
 */
import type { CandidateFile, RejectedFile, RejectionReason } from './types-admission';

export interface UploadCandidate extends CandidateFile {
    file: File;
    /** Path from the picked or dropped folder, `photos/2024/a.jpg` (Requirement 11.8). Absent for plain files. */
    relativePath?: string;
}

export function candidate(file: File, relativePath?: string): UploadCandidate {
    const path = relativePath && relativePath.includes('/') ? relativePath : undefined;
    return { file, name: file.name, size: file.size, type: file.type, ...(path ? { relativePath: path } : {}) };
}

/** Candidates from an `<input type=file>`; a folder picker fills `webkitRelativePath`. */
export function fromFileList(files: ArrayLike<File>): UploadCandidate[] {
    return Array.from(files).map((f) => candidate(f, f.webkitRelativePath || undefined));
}

/** True when the drag carries OS files (not an in-app item drag, which uses its own MIME type). */
export function isExternalFileDrag(dataTransfer: Pick<DataTransfer, 'types'> | null | undefined): boolean {
    if (!dataTransfer) return false;
    const types = Array.from(dataTransfer.types ?? []);
    return types.includes('Files') && !types.includes('application/x-laranas-items');
}

function readFile(entry: FileSystemFileEntry): Promise<File> {
    return new Promise((resolve, reject) => entry.file(resolve, reject));
}

async function readAllEntries(reader: FileSystemDirectoryReader): Promise<FileSystemEntry[]> {
    const all: FileSystemEntry[] = [];
    for (;;) {
        const batch = await new Promise<FileSystemEntry[]>((resolve, reject) => reader.readEntries(resolve, reject));
        if (batch.length === 0) return all;
        all.push(...batch);
    }
}

async function walk(entry: FileSystemEntry, prefix: string, out: UploadCandidate[]): Promise<void> {
    if (entry.isFile) {
        const file = await readFile(entry as FileSystemFileEntry);
        out.push(candidate(file, prefix ? `${prefix}${entry.name}` : undefined));
        return;
    }
    if (entry.isDirectory) {
        const children = await readAllEntries((entry as FileSystemDirectoryEntry).createReader());
        for (const child of children) await walk(child, `${prefix}${entry.name}/`, out);
    }
}

/** Files and folders of a drop. Entries are read before the first await: the browser clears the DataTransfer afterwards. */
export async function collectDropped(dataTransfer: DataTransfer): Promise<UploadCandidate[]> {
    const entries: FileSystemEntry[] = [];
    const items = Array.from(dataTransfer.items ?? []);
    for (const item of items) {
        if (item.kind !== 'file') continue;
        const entry = typeof item.webkitGetAsEntry === 'function' ? item.webkitGetAsEntry() : null;
        if (entry) entries.push(entry);
    }
    if (entries.length === 0) return fromFileList(dataTransfer.files ?? []);
    const out: UploadCandidate[] = [];
    for (const entry of entries) await walk(entry, '', out);
    return out;
}

const REASON_TEXT: Record<RejectionReason, string> = {
    type_not_allowed: 'file type is not allowed',
    exceeds_single_limit: 'file is larger than the maximum upload size',
    exceeds_quota: 'not enough storage quota left',
};

export function rejectionReasonText(reason: RejectionReason): string {
    return REASON_TEXT[reason];
}

export function rejectionLabel(rejected: RejectedFile<UploadCandidate>): string {
    return `${rejected.file.relativePath ?? rejected.file.name}: ${rejectionReasonText(rejected.reason)}`;
}

/** Names directly inside the target folder that an upload would collide with. Nested paths are left to server versioning. */
export function directConflicts(batch: readonly UploadCandidate[], existingNames: Iterable<string>): UploadCandidate[] {
    const existing = new Set(existingNames);
    return batch.filter((c) => c.relativePath === undefined && existing.has(c.name));
}
