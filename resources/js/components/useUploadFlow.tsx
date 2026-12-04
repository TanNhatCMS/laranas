import { useCallback, useEffect, useRef, useState, type ReactNode } from 'react';
import { apiPost } from '../lib/api';
import { admitBatch } from '../lib/browser/admission';
import { resolveConflicts } from '../lib/browser/conflicts';
import { layoutMode } from '../lib/browser/layout';
import { transferQueue } from '../lib/browser/transfers';
import type { ConflictDecision, RejectedFile } from '../lib/browser/types-admission';
import type { UploadQueue } from '../lib/browser/uploadQueue';
import { collectDropped, directConflicts, type UploadCandidate } from '../lib/browser/uploadFlow';
import UploadConflictDialog from './UploadConflictDialog';
import UploadRejectionAlert from './UploadRejectionAlert';

export interface UploadFlowOptions {
    /** Target folder; null disables uploading. */
    folderId: number | null;
    folderName?: string;
    /** Names already in the target folder, for conflict detection. */
    existingNames: readonly string[];
    /** Largest single file; defaults to no limit because chunked uploads do not depend on UPLOAD_MAX_SIZE_MB (Requirement 11.7). */
    maxSingleBytes?: number;
    /** Allowed types (extensions, MIME types, `image/*`); empty or absent allows all. */
    allowedTypes?: readonly string[] | null;
    /** Called when any transfer started by this flow completes, so the page can reload the folder. */
    onTransferCompleted?: () => void;
    queue?: UploadQueue;
    /** Narrow_Layout of the Browser_Shell container; the conflict dialog is a bottom sheet when true. Defaults to the window width. */
    narrow?: boolean;
}

interface Pending {
    accepted: UploadCandidate[];
    conflicts: UploadCandidate[];
    index: number;
    decisions: ConflictDecision[];
}

/** Remaining quota in bytes from the usage endpoint; unlimited when it cannot be read (the server still enforces it). */
async function remainingQuota(): Promise<number> {
    try {
        const res = await apiPost<{ used_bytes: number; quota_bytes: number }>('/api/v1/storage/usage', {});
        if (res.success && res.data) return Math.max(0, res.data.quota_bytes - res.data.used_bytes);
    } catch {
        // fall through
    }
    return Number.POSITIVE_INFINITY;
}

/**
 * Admission, conflict resolution and enqueueing for picked or dropped files (Requirements 8.9, 11.8, 11.11, 11.17 to 11.20).
 * `dialogs` holds the rejection alert and the conflict dialog; render it once on the page.
 */
export function useUploadFlow(options: UploadFlowOptions) {
    const {
        folderId,
        folderName,
        existingNames,
        maxSingleBytes = Number.POSITIVE_INFINITY,
        allowedTypes = null,
        onTransferCompleted,
    } = options;
    const queue = options.queue ?? transferQueue();
    const [rejected, setRejected] = useState<RejectedFile<UploadCandidate>[]>([]);
    const [pending, setPending] = useState<Pending | null>(null);
    const latest = useRef({ folderId, folderName, existingNames });
    latest.current = { folderId, folderName, existingNames };

    // Reload the folder when one of this flow's transfers completes.
    const ownIds = useRef(new Set<number>());
    const doneIds = useRef(new Set<number>());
    const onDone = useRef(onTransferCompleted);
    onDone.current = onTransferCompleted;
    useEffect(
        () =>
            queue.subscribe(() => {
                let fresh = false;
                for (const t of queue.getTransfers()) {
                    if (t.status === 'completed' && ownIds.current.has(t.id) && !doneIds.current.has(t.id)) {
                        doneIds.current.add(t.id);
                        fresh = true;
                    }
                }
                if (fresh) onDone.current?.();
            }),
        [queue],
    );

    const finish = useCallback(
        (accepted: UploadCandidate[], decisions: ConflictDecision[]) => {
            const { folderId: target, folderName: name, existingNames: existing } = latest.current;
            if (target === null) return;
            const direct = accepted.filter((c) => c.relativePath === undefined);
            const nested = accepted.filter((c) => c.relativePath !== undefined);
            const { enqueue } = resolveConflicts(direct, existing, decisions);
            const send = (c: UploadCandidate, fileName: string, replace: boolean) => {
                const id = queue.enqueue({
                    fileName,
                    size: c.size,
                    folderId: target,
                    folderName: name,
                    file: c.file,
                    replace,
                    ...(c.relativePath ? { relativePath: c.relativePath } : {}),
                });
                ownIds.current.add(id);
            };
            // Keep the original order for the user: nested files follow the plain ones they were picked with.
            for (const e of enqueue) send(e.file, e.name, e.replace);
            for (const c of nested) send(c, c.name, false);
        },
        [queue],
    );

    const start = useCallback(
        async (candidates: readonly UploadCandidate[]) => {
            if (latest.current.folderId === null || candidates.length === 0) return;
            const quota = await remainingQuota();
            const result = admitBatch(candidates, quota, maxSingleBytes, allowedTypes);
            setRejected(result.rejected);
            if (result.accepted.length === 0) return;
            const conflicts = directConflicts(result.accepted, latest.current.existingNames);
            if (conflicts.length === 0) {
                finish(result.accepted, []);
                return;
            }
            setPending({ accepted: result.accepted, conflicts, index: 0, decisions: [] });
        },
        [allowedTypes, finish, maxSingleBytes],
    );

    const handleDrop = useCallback(
        async (dataTransfer: DataTransfer) => {
            await start(await collectDropped(dataTransfer));
        },
        [start],
    );

    function decide(decision: ConflictDecision) {
        if (!pending) return;
        const decisions = [...pending.decisions, decision];
        if (decision.applyToAll || pending.index + 1 >= pending.conflicts.length) {
            setPending(null);
            finish(pending.accepted, decisions);
        } else {
            setPending({ ...pending, index: pending.index + 1, decisions });
        }
    }

    const narrow = options.narrow ?? (typeof window !== 'undefined' && layoutMode(window.innerWidth) === 'narrow');
    const dialogs: ReactNode = (
        <>
            <UploadRejectionAlert rejected={rejected} onClose={() => setRejected([])} />
            {pending && (
                <UploadConflictDialog
                    fileName={pending.conflicts[pending.index].name}
                    remaining={pending.conflicts.length - pending.index - 1}
                    sheet={narrow}
                    onDecide={decide}
                />
            )}
        </>
    );

    return { start, handleDrop, dialogs };
}
