import type { AdmissionResult, CandidateFile, RejectedFile } from './types-admission';

function typeAllowed(file: CandidateFile, allowedTypes: readonly string[] | null | undefined): boolean {
    if (!allowedTypes || allowedTypes.length === 0) {
        return true;
    }
    const mime = file.type.toLowerCase();
    const dot = file.name.lastIndexOf('.');
    const ext = dot >= 0 ? file.name.slice(dot).toLowerCase() : '';
    return allowedTypes.some((raw) => {
        const t = raw.trim().toLowerCase();
        if (t === '') return false;
        if (t.startsWith('.')) return ext === t;
        if (t.endsWith('/*')) return mime.startsWith(t.slice(0, -1));
        return mime === t;
    });
}

/**
 * Split a batch into accepted and rejected files. Files are admitted in the
 * given order while the running total of accepted sizes fits the remaining
 * quota; a later file that would not fit is rejected, valid files still pass.
 * An empty or null `allowedTypes` allows every type.
 */
export function admitBatch<T extends CandidateFile>(
    files: readonly T[],
    quotaRemaining: number,
    maxSingleBytes: number,
    allowedTypes: readonly string[] | null | undefined,
): AdmissionResult<T> {
    const accepted: T[] = [];
    const rejected: RejectedFile<T>[] = [];
    let total = 0;
    for (const file of files) {
        if (!typeAllowed(file, allowedTypes)) {
            rejected.push({ file, reason: 'type_not_allowed' });
        } else if (file.size > maxSingleBytes) {
            rejected.push({ file, reason: 'exceeds_single_limit' });
        } else if (total + file.size > quotaRemaining) {
            rejected.push({ file, reason: 'exceeds_quota' });
        } else {
            total += file.size;
            accepted.push(file);
        }
    }
    return { accepted, rejected };
}
