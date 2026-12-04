import type { BulkFailure } from './browserTypes';

interface BulkFailureDialogProps {
    /** Successful items stay applied; only failures are listed (Requirement 18.17). */
    appliedCount: number;
    failures: readonly BulkFailure[];
    onClose: () => void;
}

export default function BulkFailureDialog({ appliedCount, failures, onClose }: BulkFailureDialogProps) {
    if (failures.length === 0) return null;
    return (
        <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/40">
            <div
                role="alertdialog"
                aria-modal="true"
                aria-labelledby="bulk-failure-title"
                className="w-full max-w-md rounded bg-white p-4 shadow-lg"
            >
                <h2 id="bulk-failure-title" className="text-lg font-semibold">
                    Some items could not be processed
                </h2>
                <p className="mt-1 text-sm text-gray-600">
                    {appliedCount} item{appliedCount === 1 ? '' : 's'} succeeded and stay applied. {failures.length}{' '}
                    failed:
                </p>
                <ul className="mt-2 max-h-60 space-y-1 overflow-auto text-sm">
                    {failures.map((f) => (
                        <li key={String(f.id)}>
                            <span className="font-medium">{f.name ?? `#${f.id}`}</span>: {f.reason}
                        </li>
                    ))}
                </ul>
                <div className="mt-4 text-right">
                    <button
                        type="button"
                        className="rounded bg-blue-600 px-3 py-1.5 text-sm text-white"
                        onClick={onClose}
                    >
                        Close
                    </button>
                </div>
            </div>
        </div>
    );
}
