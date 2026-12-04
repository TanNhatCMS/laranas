import { useEffect, useState } from 'react';
import { convertBytes } from '../lib/api';
import { layoutMode } from '../lib/browser/layout';
import { canCancel, canRetry, type Transfer, type TransferStatus } from '../lib/browser/uploadQueue';
import { useTransfers } from './TransferProvider';

const STATUS_LABEL: Record<TransferStatus, string> = {
    queued: 'Queued',
    uploading: 'Uploading',
    completed: 'Completed',
    failed: 'Failed',
    expired: 'Expired',
    cancelled: 'Cancelled',
};

function currentMode() {
    return layoutMode(typeof window === 'undefined' ? 1024 : window.innerWidth);
}

function TransferRow({ transfer }: { transfer: Transfer }) {
    const { queue } = useTransfers();
    const { request, status, progress, error } = transfer;
    const name = request.relativePath ?? request.fileName;
    return (
        <li className="border-b border-gray-200 px-3 py-2 text-sm last:border-b-0" data-testid="transfer-row">
            <div className="flex items-center justify-between gap-2">
                <span className="truncate font-medium" title={name}>
                    {name}
                </span>
                <span className="shrink-0 text-xs text-gray-500">{convertBytes(request.size)}</span>
            </div>
            {request.folderName ? <div className="truncate text-xs text-gray-500">{request.folderName}</div> : null}
            <div className="mt-1 flex items-center gap-2">
                <div
                    role="progressbar"
                    aria-label={`Upload progress for ${name}`}
                    aria-valuemin={0}
                    aria-valuemax={100}
                    aria-valuenow={progress}
                    className="h-2 flex-1 overflow-hidden rounded bg-gray-200"
                >
                    <div className="h-full bg-blue-600" style={{ width: `${progress}%` }} />
                </div>
                <span className="w-10 text-right text-xs tabular-nums">{progress}%</span>
            </div>
            <div className="mt-1 flex items-center justify-between gap-2">
                <span className="text-xs" data-testid="transfer-status">
                    {STATUS_LABEL[status]}
                </span>
                <span className="flex gap-2">
                    {canCancel(status) ? (
                        <button
                            type="button"
                            className="min-h-11 px-2 text-xs text-red-600 underline sm:min-h-0"
                            onClick={() => queue.cancel(transfer.id)}
                        >
                            Cancel
                        </button>
                    ) : null}
                    {canRetry(status) ? (
                        <button
                            type="button"
                            className="min-h-11 px-2 text-xs text-blue-600 underline sm:min-h-0"
                            onClick={() => queue.retry(transfer.id)}
                        >
                            Retry
                        </button>
                    ) : null}
                </span>
            </div>
            {error ? (
                <p role="alert" className="mt-1 text-xs text-red-600">
                    {error}
                </p>
            ) : null}
        </li>
    );
}

/** Floating list of transfers. Starts collapsed in Narrow_Layout and expands into a scrollable list. */
export default function TransferWidget() {
    const { transfers } = useTransfers();
    const [mode, setMode] = useState(currentMode);
    const [expanded, setExpanded] = useState(() => currentMode() !== 'narrow');

    useEffect(() => {
        const onResize = () => {
            const next = currentMode();
            setMode((prev) => {
                if (prev !== next) setExpanded(next !== 'narrow');
                return next;
            });
        };
        window.addEventListener('resize', onResize);
        return () => window.removeEventListener('resize', onResize);
    }, []);

    if (transfers.length === 0) return null;

    const active = transfers.filter((t) => t.status === 'queued' || t.status === 'uploading').length;
    const summary = active > 0 ? `${active} uploading` : `${transfers.length} transfers`;

    return (
        <section
            aria-label="Transfers"
            data-layout={mode}
            className="fixed right-2 bottom-2 z-50 w-80 max-w-[calc(100vw-1rem)] rounded border border-gray-300 bg-white shadow-lg"
        >
            <button
                type="button"
                aria-expanded={expanded}
                aria-controls="transfer-list"
                className="flex min-h-11 w-full items-center justify-between px-3 py-2 text-sm font-medium"
                onClick={() => setExpanded((v) => !v)}
            >
                <span>{summary}</span>
                <span aria-hidden="true">{expanded ? '▾' : '▴'}</span>
            </button>
            {expanded ? (
                <ul id="transfer-list" className="max-h-64 overflow-y-auto border-t border-gray-200">
                    {transfers.map((t) => (
                        <TransferRow key={t.id} transfer={t} />
                    ))}
                </ul>
            ) : null}
        </section>
    );
}
