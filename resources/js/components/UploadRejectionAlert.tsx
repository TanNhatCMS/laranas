import type { RejectedFile } from '../lib/browser/types-admission';
import { rejectionLabel, type UploadCandidate } from '../lib/browser/uploadFlow';

/** One alert naming every rejected file and its reason (Requirement 8.9). */
export default function UploadRejectionAlert({
    rejected,
    onClose,
}: {
    rejected: readonly RejectedFile<UploadCandidate>[];
    onClose: () => void;
}) {
    if (rejected.length === 0) return null;
    return (
        <div role="alert" className="mb-3 rounded bg-red-50 px-3 py-2 text-sm text-red-700">
            <button type="button" aria-label="Dismiss" className="float-right" onClick={onClose}>
                ✕
            </button>
            <p className="font-medium">
                {rejected.length === 1 ? '1 file was not uploaded:' : `${rejected.length} files were not uploaded:`}
            </p>
            <ul className="list-disc pl-5">
                {rejected.map((r, i) => (
                    <li key={`${r.file.relativePath ?? r.file.name}-${i}`}>{rejectionLabel(r)}</li>
                ))}
            </ul>
        </div>
    );
}
