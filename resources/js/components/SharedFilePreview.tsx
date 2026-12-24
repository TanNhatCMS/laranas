import { useEffect, useState } from 'react';
import { convertBytes } from '../lib/api';
import { OFFICE_PREVIEW_FAILED, fetchSharedPreview } from '../lib/officePreview';
import { fetchShareBlob } from '../lib/shareLink';
import type { FileItem } from '../types/models';
import type { OfficePreviewData } from '../types/officePreview';
import OfficeViewer from './OfficeViewer';
import { previewKind } from './PreviewPane';

interface SharedFilePreviewProps {
    token: string;
    file: FileItem;
    /** The link allows downloads (role and no block-download flag). */
    canDownload: boolean;
    /** Back to the folder listing; omitted when the link shares this file alone. */
    onBack?: () => void;
}

type ViewState =
    | { status: 'loading' }
    | { status: 'office'; preview: OfficePreviewData }
    | { status: 'image'; url: string }
    | { status: 'none'; message?: string };

/** Preview of one file opened through a share link: Office/text files and pictures, others offer a download. */
export default function SharedFilePreview({ token, file, canDownload, onBack }: SharedFilePreviewProps) {
    const [view, setView] = useState<ViewState>({ status: 'loading' });
    const [downloadError, setDownloadError] = useState<string | null>(null);
    const kind = previewKind(file);

    useEffect(() => {
        let cancelled = false;
        let objectUrl: string | null = null;
        setView({ status: 'loading' });
        const done = (next: ViewState) => {
            if (!cancelled) setView(next);
        };
        const fail = (error: unknown) =>
            done({
                status: 'none',
                message: error instanceof Error && error.message ? error.message : OFFICE_PREVIEW_FAILED,
            });
        if (kind === 'office') {
            fetchSharedPreview(token, file.id)
                .then((preview) => done({ status: 'office', preview }))
                .catch(fail);
        } else if (kind === 'image') {
            fetchShareBlob(token, file.id, 'preview')
                .then((blob) => {
                    objectUrl = URL.createObjectURL(blob);
                    done({ status: 'image', url: objectUrl });
                })
                .catch(fail);
        } else {
            done({ status: 'none' });
        }
        return () => {
            cancelled = true;
            if (objectUrl) URL.revokeObjectURL(objectUrl);
        };
    }, [token, file.id, kind]);

    async function download() {
        setDownloadError(null);
        try {
            const blob = await fetchShareBlob(token, file.id, 'download');
            const url = URL.createObjectURL(blob);
            const anchor = document.createElement('a');
            anchor.href = url;
            anchor.download = file.name;
            anchor.click();
            URL.revokeObjectURL(url);
        } catch (error) {
            setDownloadError(error instanceof Error ? error.message : 'Không tải xuống được tập tin.');
        }
    }

    return (
        <section aria-label={`Xem trước ${file.name}`} className="flex flex-col gap-3">
            <div className="flex flex-wrap items-center gap-2">
                {onBack && (
                    <button
                        type="button"
                        className="rounded border border-gray-300 px-3 py-1.5 text-sm"
                        onClick={onBack}
                    >
                        ← Quay lại
                    </button>
                )}
                <h2 className="min-w-0 flex-1 truncate text-base font-semibold text-gray-900">{file.name}</h2>
                <span className="text-xs text-gray-500">{convertBytes(file.size)}</span>
                {canDownload && (
                    <button
                        type="button"
                        className="rounded bg-blue-600 px-3 py-1.5 text-sm font-medium text-white"
                        onClick={() => void download()}
                    >
                        Tải xuống
                    </button>
                )}
            </div>
            {downloadError && (
                <p role="alert" className="text-sm text-red-600">
                    {downloadError}
                </p>
            )}
            <div className="flex min-h-[40vh] items-center justify-center rounded border border-gray-200 bg-gray-50 p-2">
                {view.status === 'loading' && <p className="text-sm text-gray-500">Đang tải…</p>}
                {view.status === 'office' && <OfficeViewer preview={view.preview} name={file.name} />}
                {view.status === 'image' && (
                    <img src={view.url} alt={file.name} className="max-h-[75vh] max-w-full object-contain" />
                )}
                {view.status === 'none' && (
                    <p data-testid="shared-preview-unavailable" className="text-sm text-gray-600">
                        {view.message ??
                            (canDownload
                                ? 'Chưa xem trước được loại tập tin này. Bạn có thể tải xuống để xem.'
                                : 'Chưa xem trước được loại tập tin này.')}
                    </p>
                )}
            </div>
        </section>
    );
}
