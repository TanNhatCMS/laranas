import { useEffect, useState } from 'react';
import MainList from '../components/MainList';
import Spinner from '../components/Spinner';
import { apiPost } from '../lib/api';
import type { FileItem, Folder, Item } from '../types/models';
import { isFile } from '../types/models';

interface TrashListProps {
    onBack: () => void;
    onChanged: () => void;
}

/** Thung rac: POST /api/v1/trash tra folder + file da xoa mem; khoi phuc hoac
 * xoa vinh vien tung muc (giong TrashListComponent goc). */
export default function TrashList({ onBack, onChanged }: TrashListProps) {
    const [folders, setFolders] = useState<Folder[]>([]);
    const [files, setFiles] = useState<FileItem[]>([]);
    const [isLoading, setIsLoading] = useState(true);
    const [error, setError] = useState('');
    const [message, setMessage] = useState('');

    async function load() {
        setIsLoading(true);
        try {
            const res = await apiPost<{ trash: { folders: Folder[]; files: FileItem[] } }>('/api/v1/trash', {});
            setFolders(res.data?.trash.folders ?? []);
            setFiles(res.data?.trash.files ?? []);
        } catch (err) {
            setError(err instanceof Error ? err.message : 'Không tải được thùng rác.');
        } finally {
            setIsLoading(false);
        }
    }

    useEffect(() => {
        void load();
    }, []);

    async function restore(item: Item) {
        try {
            const path = isFile(item) ? '/api/v1/file/restore' : '/api/v1/folders/restore';
            const res = await apiPost(path, { id: item.id });
            if (res.success) {
                setMessage('Đã khôi phục.');
                await load();
                onChanged();
            } else {
                setError(res.message ?? 'Không khôi phục được.');
            }
        } catch (err) {
            setError(err instanceof Error ? err.message : 'Không khôi phục được.');
        }
    }

    async function deletePermanently(item: Item) {
        if (!window.confirm(`Xóa vĩnh viễn "${item.name}"? Không thể hoàn tác.`)) return;
        try {
            const path = isFile(item) ? '/api/v1/file/delete-permanently' : '/api/v1/folders/delete-permanently';
            const res = await apiPost(path, { id: item.id });
            if (res.success) {
                setMessage('Đã xóa vĩnh viễn.');
                await load();
                onChanged();
            } else {
                setError(res.message ?? 'Không xóa được.');
            }
        } catch (err) {
            setError(err instanceof Error ? err.message : 'Không xóa được.');
        }
    }

    const items: Item[] = [...folders, ...files];

    return (
        <section>
            <div className="mb-3 flex items-center justify-between">
                <h1 className="text-lg font-semibold">Thùng rác</h1>
                <button type="button" onClick={onBack} className="rounded-md bg-gray-200 px-3 py-1.5 text-sm">
                    ← Quay lại
                </button>
            </div>
            {error && <p className="mb-3 text-sm text-red-600">{error}</p>}
            {message && <p className="mb-3 text-sm text-green-600">{message}</p>}
            {isLoading ? (
                <Spinner />
            ) : (
                <MainList
                    items={items}
                    trashed
                    onOpenFolder={() => undefined}
                    onViewFile={() => undefined}
                    onRename={() => undefined}
                    onDelete={() => undefined}
                    onRestore={(item) => void restore(item)}
                    onDeletePermanently={(item) => void deletePermanently(item)}
                    onToggleShortcut={() => undefined}
                />
            )}
        </section>
    );
}
