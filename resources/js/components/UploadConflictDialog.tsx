import { useEffect, useState } from 'react';
import type { ConflictDecision } from '../lib/browser/types-admission';

interface UploadConflictDialogProps {
    /** Name that already exists in the target folder. */
    fileName: string;
    /** Further conflicts after this one; the apply-to-all box shows only when above zero. */
    remaining: number;
    /** Render as a bottom sheet (Narrow_Layout). */
    sheet?: boolean;
    onDecide: (decision: ConflictDecision) => void;
}

const btn = 'rounded border border-gray-300 px-3 py-1.5 text-sm hover:bg-gray-50 min-h-11 min-w-11';

/** Replace, keep both or skip for one conflicting upload; optionally for every remaining conflict (Requirements 11.17 to 11.20). */
export default function UploadConflictDialog({
    fileName,
    remaining,
    sheet = false,
    onDecide,
}: UploadConflictDialogProps) {
    const [all, setAll] = useState(false);

    // A new conflict starts with the box cleared.
    useEffect(() => setAll(false), [fileName]);

    const decide = (action: ConflictDecision['action']) => onDecide({ action, applyToAll: all && remaining > 0 });

    return (
        <div className={`fixed inset-0 z-50 flex bg-black/40 ${sheet ? 'items-end' : 'items-center justify-center'}`}>
            <div
                role="dialog"
                aria-modal="true"
                aria-labelledby="upload-conflict-title"
                data-testid="upload-conflict"
                data-layout={sheet ? 'sheet' : 'dialog'}
                className={`bg-white p-4 shadow-lg ${sheet ? 'w-full rounded-t-lg' : 'w-full max-w-sm rounded'}`}
            >
                <h2 id="upload-conflict-title" className="text-lg font-semibold">
                    “{fileName}” already exists
                </h2>
                <p className="mt-1 text-sm text-gray-600">
                    Replace it with a new version, keep both files, or skip this upload.
                </p>
                {remaining > 0 && (
                    <label className="mt-3 flex items-center gap-2 text-sm">
                        <input type="checkbox" checked={all} onChange={(e) => setAll(e.target.checked)} />
                        Apply to all ({remaining} more)
                    </label>
                )}
                <div className={`mt-4 flex gap-2 ${sheet ? 'flex-col' : 'justify-end'}`}>
                    <button type="button" className={btn} onClick={() => decide('skip')}>
                        Skip
                    </button>
                    <button type="button" className={btn} onClick={() => decide('keep_both')}>
                        Keep both
                    </button>
                    <button
                        type="button"
                        className={`${btn} bg-blue-600 text-white hover:bg-blue-700`}
                        onClick={() => decide('replace')}
                    >
                        Replace
                    </button>
                </div>
            </div>
        </div>
    );
}
