import { useEffect, useState } from 'react';
import { convertBytes } from '../lib/api';
import { stepPreview } from '../lib/browser/previewNav';
import { OFFICE_PREVIEW_FAILED, fetchOfficePreview } from '../lib/officePreview';
import type { FileItem } from '../types/models';
import type { OfficePreviewData } from '../types/officePreview';
import Breadcrumb from './Breadcrumb';
import type { BreadcrumbSegment } from './browserTypes';
import { fileIcon } from './mainListTypes';
import OfficeViewer from './OfficeViewer';

export type PreviewKind = 'image' | 'video' | 'pdf' | 'office' | 'unsupported';

const IMAGE_EXT = /\.(png|jpe?g|gif|webp|bmp|svg|avif)$/i;
const VIDEO_EXT = /\.(mp4|webm|ogv|mov|m4v)$/i;
/** Files the server can read for a preview: Word, Excel, PowerPoint (not the older doc/xls/ppt), text, CSV, Markdown. */
const OFFICE_EXT = /\.(docx|xlsx|pptx|txt|log|json|xml|ya?ml|ini|csv|tsv|md|markdown)$/i;

/** Which viewer a file gets; anything else falls back to the details view. */
export function previewKind(file: Pick<FileItem, 'name' | 'type'>): PreviewKind {
    if (file.type === 'link') return 'unsupported';
    if (file.type === 'image' || IMAGE_EXT.test(file.name)) return 'image';
    if (file.type === 'video' || VIDEO_EXT.test(file.name)) return 'video';
    if (/\.pdf$/i.test(file.name)) return 'pdf';
    if (OFFICE_EXT.test(file.name)) return 'office';
    return 'unsupported';
}

interface PreviewPaneProps {
    /** File being previewed. */
    file: FileItem;
    /** Files of the current folder in the current sort order (Previous and Next walk this list). */
    files: readonly FileItem[];
    /** Folder breadcrumb; the file name is appended after it. */
    breadcrumb?: BreadcrumbSegment[];
    onNavigateFolder?: (folderId: number | null) => void;
    onSelect: (id: number) => void;
    /** Back button and Escape. */
    onClose: () => void;
    /** Signed URL used to display or download the file; null when it cannot be obtained. */
    resolveUrl: (file: FileItem) => Promise<string | null>;
    /** Download right and no block-download flag (Requirement 10.12). */
    allowDownload: boolean;
    /** Text content of a docx/xlsx/pptx file; rejects with a message to show. */
    loadOfficePreview?: (file: FileItem) => Promise<OfficePreviewData>;
}

type OfficeState =
    | { status: 'loading' }
    | { status: 'ready'; preview: OfficePreviewData }
    | { status: 'error'; message: string };

export default function PreviewPane({
    file,
    files,
    breadcrumb,
    onNavigateFolder,
    onSelect,
    onClose,
    resolveUrl,
    allowDownload,
    loadOfficePreview = fetchOfficePreview,
}: PreviewPaneProps) {
    const [url, setUrl] = useState<string | null>(null);
    const [state, setState] = useState<'loading' | 'ready' | 'error'>('loading');
    const [office, setOffice] = useState<OfficeState>({ status: 'loading' });
    const kind = previewKind(file);

    useEffect(() => {
        if (kind !== 'office') return;
        let cancelled = false;
        setOffice({ status: 'loading' });
        loadOfficePreview(file)
            .then((preview) => {
                if (!cancelled) setOffice({ status: 'ready', preview });
            })
            .catch((error: unknown) => {
                if (cancelled) return;
                const message = error instanceof Error && error.message ? error.message : OFFICE_PREVIEW_FAILED;
                setOffice({ status: 'error', message });
            });
        return () => {
            cancelled = true;
        };
        // eslint-disable-next-line react-hooks/exhaustive-deps -- only a different file needs a new preview
    }, [file.id, file.path, kind, loadOfficePreview]);

    useEffect(() => {
        let cancelled = false;
        setUrl(null);
        setState('loading');
        resolveUrl(file)
            .then((u) => {
                if (cancelled) return;
                setUrl(u);
                setState(u ? 'ready' : 'error');
            })
            .catch(() => {
                if (!cancelled) setState('error');
            });
        return () => {
            cancelled = true;
        };
        // eslint-disable-next-line react-hooks/exhaustive-deps -- only a different file needs a new URL
    }, [file.id, file.path, resolveUrl]);

    const previousId = stepPreview(files, file.id, 'previous');
    const nextId = stepPreview(files, file.id, 'next');
    const index = files.findIndex((f) => f.id === file.id);
    const atStart = previousId === null || previousId === file.id;
    const atEnd = nextId === null || nextId === file.id;

    useEffect(() => {
        const onKeyDown = (event: KeyboardEvent) => {
            if (event.key === 'Escape') {
                event.preventDefault();
                onClose();
            } else if (event.key === 'ArrowLeft' && !atStart && previousId !== null) {
                onSelect(Number(previousId));
            } else if (event.key === 'ArrowRight' && !atEnd && nextId !== null) {
                onSelect(Number(nextId));
            }
        };
        document.addEventListener('keydown', onKeyDown);
        return () => document.removeEventListener('keydown', onKeyDown);
    }, [onClose, onSelect, atStart, atEnd, previousId, nextId]);

    // The office viewer needs the preview only; the signed URL is just for the download button.
    const showViewer = kind === 'office' ? office.status !== 'error' : kind !== 'unsupported' && state !== 'error';

    return (
        <section aria-label={`Xem trước ${file.name}`} className="flex flex-col gap-3">
            <div className="flex flex-wrap items-center gap-2">
                <button type="button" className="rounded border border-gray-300 px-3 py-1.5 text-sm" onClick={onClose}>
                    ← Quay lại
                </button>
                <div className="flex min-w-0 flex-1 flex-wrap items-center gap-1 text-sm">
                    {breadcrumb && onNavigateFolder && (
                        <Breadcrumb segments={breadcrumb} onNavigate={onNavigateFolder} />
                    )}
                    <span aria-hidden="true" className="text-gray-400">
                        /
                    </span>
                    <span className="truncate font-semibold text-gray-900" aria-current="page">
                        {file.name}
                    </span>
                </div>
                <button
                    type="button"
                    className="rounded border border-gray-300 px-3 py-1.5 text-sm disabled:opacity-40"
                    disabled={atStart}
                    onClick={() => previousId !== null && onSelect(Number(previousId))}
                >
                    Trước
                </button>
                <button
                    type="button"
                    className="rounded border border-gray-300 px-3 py-1.5 text-sm disabled:opacity-40"
                    disabled={atEnd}
                    onClick={() => nextId !== null && onSelect(Number(nextId))}
                >
                    Sau
                </button>
                {index >= 0 && (
                    <span className="text-xs text-gray-500">
                        {index + 1} / {files.length}
                    </span>
                )}
                {allowDownload && url && (
                    <a
                        href={url}
                        download={file.name}
                        className="rounded bg-blue-600 px-3 py-1.5 text-sm font-medium text-white"
                    >
                        Tải xuống
                    </a>
                )}
            </div>

            {showViewer ? (
                <div className="flex min-h-[50vh] items-center justify-center rounded border border-gray-200 bg-gray-50 p-2">
                    {kind === 'office' && office.status === 'loading' && (
                        <p className="text-sm text-gray-500">Đang tải…</p>
                    )}
                    {kind === 'office' && office.status === 'ready' && (
                        <OfficeViewer preview={office.preview} name={file.name} />
                    )}
                    {kind !== 'office' && state === 'loading' && <p className="text-sm text-gray-500">Đang tải…</p>}
                    {state === 'ready' && url && kind === 'image' && (
                        <img src={url} alt={file.name} className="max-h-[75vh] max-w-full object-contain" />
                    )}
                    {state === 'ready' && url && kind === 'video' && (
                        <video src={url} controls className="max-h-[75vh] max-w-full">
                            <track kind="captions" />
                        </video>
                    )}
                    {state === 'ready' && url && kind === 'pdf' && (
                        <iframe src={url} title={file.name} className="h-[75vh] w-full border-0" />
                    )}
                </div>
            ) : (
                <div
                    data-testid="preview-unsupported"
                    className="flex flex-col items-center gap-2 rounded border border-gray-200 bg-gray-50 p-8 text-center"
                >
                    <span className="text-6xl" aria-hidden>
                        {fileIcon(file)}
                    </span>
                    <p className="text-base font-semibold text-gray-900">{file.name}</p>
                    <dl className="text-sm text-gray-600">
                        <div>
                            <dt className="inline font-medium">Kích thước: </dt>
                            <dd className="inline">{convertBytes(file.size)}</dd>
                        </div>
                        <div>
                            <dt className="inline font-medium">Loại: </dt>
                            <dd className="inline">{file.type}</dd>
                        </div>
                    </dl>
                    {kind === 'office' && office.status === 'error' && (
                        <p className="text-sm text-red-600">{office.message}</p>
                    )}
                    {kind !== 'unsupported' && kind !== 'office' && state === 'error' && (
                        <p className="text-sm text-red-600">Không tải được bản xem trước.</p>
                    )}
                </div>
            )}
        </section>
    );
}
