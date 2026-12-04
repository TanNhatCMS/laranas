import { useEffect, useState } from 'react';
import BrowserShell from '../components/BrowserShell';
import { apiPost } from '../lib/api';
import { summariseBulk } from '../lib/browser/bulk';
import { itemKey, type ItemKey } from '../lib/browser/selection';
import { parseKey, trashPath, type TrashOperation } from '../lib/browser/starShare';
import type { BulkFailure } from '../components/browserTypes';
import type { BrowserItem } from '../lib/browser/types-actions';
import type { FileItem, Folder, Item } from '../types/models';

const NO_BROWSER_ITEMS: ReadonlyMap<ItemKey, BrowserItem> = new Map();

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
    const [bulkResult, setBulkResult] = useState<{ appliedCount: number; failures: readonly BulkFailure[] } | null>(
        null,
    );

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

    /** One request per item; successes stay applied and failures are listed with their reason. */
    async function runTrash(entries: { key: ItemKey; name: string }[], operation: TrashOperation, done: string) {
        const results = [];
        for (const entry of entries) {
            const { kind, id } = parseKey(entry.key);
            try {
                const res = await apiPost(trashPath(kind, operation), { id });
                results.push({ id, name: entry.name, ok: res.success, reason: res.message });
            } catch (err) {
                results.push({
                    id,
                    name: entry.name,
                    ok: false,
                    reason: err instanceof Error ? err.message : undefined,
                });
            }
        }
        const summary = summariseBulk(results);
        setError('');
        if (summary.failures.length > 0)
            setBulkResult({ appliedCount: summary.applied.length, failures: summary.failures });
        else setMessage(done);
        await load();
        onChanged();
    }

    const byKey = new Map<ItemKey, Item>([...folders, ...files].map((i) => [itemKey(i), i]));
    const entriesFor = (keys: readonly ItemKey[]) => keys.map((key) => ({ key, name: byKey.get(key)?.name ?? key }));

    function restoreKeys(keys: readonly ItemKey[]) {
        void runTrash(entriesFor(keys), 'restore', 'Đã khôi phục.');
    }

    function deleteKeys(keys: readonly ItemKey[]) {
        const label = keys.length === 1 ? `"${byKey.get(keys[0])?.name ?? ''}"` : `${keys.length} mục`;
        if (!window.confirm(`Xóa vĩnh viễn ${label}? Không thể hoàn tác.`)) return;
        void runTrash(entriesFor(keys), 'delete-permanently', 'Đã xóa vĩnh viễn.');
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
            <BrowserShell
                items={items}
                browserItems={NO_BROWSER_ITEMS}
                loading={isLoading}
                emptyPage="trash"
                enableContextMenu={false}
                onAction={() => undefined}
                toolbarExtra={(keys) => [
                    { label: 'Khôi phục', run: () => restoreKeys(keys) },
                    { label: 'Xóa vĩnh viễn', run: () => deleteKeys(keys) },
                ]}
                bulkResult={bulkResult}
                onBulkResultClose={() => setBulkResult(null)}
                listProps={{
                    trashed: true,
                    onRestore: (item) => restoreKeys([itemKey(item)]),
                    onDeletePermanently: (item) => deleteKeys([itemKey(item)]),
                }}
            />
        </section>
    );
}
