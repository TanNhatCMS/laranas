import { useCallback, useEffect, useState } from 'react';
import { apiPost, convertBytes } from '../lib/api';
import type { FileItem } from '../types/models';

export interface FileVersionInfo {
    id: number;
    version_number: number;
    size: number;
    created_by_name: string;
    created_at: string;
}

interface VersionHistoryProps {
    file: FileItem;
    /** Edit rights on the file's folder; restore is shown only then. */
    canEdit: boolean;
    onClose: () => void;
    onRestored?: () => void;
    /** Download of the current content (the API has no per-version download). */
    onDownload?: (file: FileItem) => void;
}

export default function VersionHistory({ file, canEdit, onClose, onRestored, onDownload }: VersionHistoryProps) {
    const [versions, setVersions] = useState<FileVersionInfo[]>([]);
    const [error, setError] = useState('');
    const [confirming, setConfirming] = useState<FileVersionInfo | null>(null);

    const load = useCallback(async () => {
        try {
            const res = await apiPost<{ versions: FileVersionInfo[] }>('/api/v1/file/versions', { id: file.id });
            if (res.success && res.data) setVersions(res.data.versions ?? []);
            else setError(res.message ?? 'Không tải được lịch sử phiên bản.');
        } catch (err) {
            setError(err instanceof Error ? err.message : 'Đã có lỗi xảy ra.');
        }
    }, [file.id]);

    useEffect(() => {
        void load();
    }, [load]);

    async function restore(version: FileVersionInfo) {
        setConfirming(null);
        setError('');
        try {
            const res = await apiPost('/api/v1/file/versions/restore', {
                id: file.id,
                version_number: version.version_number,
            });
            if (res.success) {
                onRestored?.();
                await load();
            } else setError(res.message ?? 'Không khôi phục được phiên bản.');
        } catch (err) {
            setError(err instanceof Error ? err.message : 'Đã có lỗi xảy ra.');
        }
    }

    return (
        <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/40">
            <div
                role="dialog"
                aria-label={`Phiên bản ${file.name}`}
                className="w-full max-w-xl rounded-lg bg-white p-4 shadow-xl"
            >
                <h2 className="mb-3 text-lg font-semibold">Lịch sử phiên bản: {file.name}</h2>
                {error && <p className="mb-2 rounded bg-red-50 px-3 py-2 text-sm text-red-700">{error}</p>}
                {versions.length === 0 ? (
                    <p className="text-sm text-gray-500">Chưa có phiên bản nào.</p>
                ) : (
                    <table className="w-full text-left text-sm">
                        <thead>
                            <tr className="text-xs text-gray-600">
                                <th>Phiên bản</th>
                                <th>Kích thước</th>
                                <th>Người tạo</th>
                                <th>Thời gian</th>
                                <th />
                            </tr>
                        </thead>
                        <tbody>
                            {versions.map((v) => (
                                <tr key={v.id} className="border-t">
                                    <td>v{v.version_number}</td>
                                    <td>{convertBytes(v.size)}</td>
                                    <td>{v.created_by_name}</td>
                                    <td>{v.created_at}</td>
                                    <td className="space-x-2 text-right">
                                        {onDownload && (
                                            <button
                                                type="button"
                                                className="text-xs text-blue-600"
                                                onClick={() => onDownload(file)}
                                            >
                                                Tải xuống
                                            </button>
                                        )}
                                        {canEdit && (
                                            <button
                                                type="button"
                                                className="text-xs text-blue-600"
                                                onClick={() => setConfirming(v)}
                                            >
                                                Khôi phục
                                            </button>
                                        )}
                                    </td>
                                </tr>
                            ))}
                        </tbody>
                    </table>
                )}
                {confirming && (
                    <div
                        role="alertdialog"
                        aria-label="Xác nhận khôi phục"
                        className="mt-3 rounded border border-yellow-300 bg-yellow-50 p-3 text-sm"
                    >
                        <p>Khôi phục phiên bản v{confirming.version_number}? Nội dung hiện tại sẽ được thay thế.</p>
                        <div className="mt-2 flex gap-2">
                            <button
                                type="button"
                                className="rounded-md bg-blue-600 px-3 py-1 text-white"
                                onClick={() => void restore(confirming)}
                            >
                                Xác nhận
                            </button>
                            <button
                                type="button"
                                className="rounded-md bg-gray-200 px-3 py-1"
                                onClick={() => setConfirming(null)}
                            >
                                Hủy
                            </button>
                        </div>
                    </div>
                )}
                <div className="mt-4 text-right">
                    <button type="button" onClick={onClose} className="rounded-md bg-gray-200 px-3 py-1.5 text-sm">
                        Đóng
                    </button>
                </div>
            </div>
        </div>
    );
}
