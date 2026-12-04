import { router } from '@inertiajs/react';
import { useCallback, useEffect, useMemo, useState } from 'react';
import { apiPost } from '../lib/api';
import { itemKey, type ItemKey } from '../lib/browser/selection';
import { nextStarState, setStar } from '../lib/browser/starShare';
import type { FileItem, Item } from '../types/models';
import { isFile } from '../types/models';
import BrowserShell from './BrowserShell';
import type { BrowserAction, BrowserItem } from './browserTypes';
import type { EmptyStatePage } from './EmptyState';
import { toBrowserItem } from './mainListTypes';
import MobileNav from './MobileNav';
import TopMenu from './TopMenu';

interface DriveViewPageProps {
    title: string;
    /** POST endpoint returning `{ items }` (array or paginator). */
    endpoint: '/api/v1/starred' | '/api/v1/recent' | '/api/v1/shared-with-me';
    emptyPage: Extract<EmptyStatePage, 'starred' | 'recent' | 'shared'>;
    navKey: 'starred' | 'recent' | 'shared';
}

type ServerItem = Item & { item_type?: 'file' | 'folder'; starred?: boolean };

/** `items` is a plain array (starred, shared) or a paginator with `data` (recent). */
export function extractItems(value: unknown): ServerItem[] {
    if (Array.isArray(value)) return value as ServerItem[];
    if (value && typeof value === 'object' && Array.isArray((value as { data?: unknown }).data)) {
        return (value as { data: ServerItem[] }).data;
    }
    return [];
}

/** Shared body of the Starred, Recent and Shared-with-me pages: loads one list and shows it in BrowserShell. */
export default function DriveViewPage({ title, endpoint, emptyPage, navKey }: DriveViewPageProps) {
    const [items, setItems] = useState<ServerItem[]>([]);
    const [loading, setLoading] = useState(true);
    const [error, setError] = useState('');

    const load = useCallback(async () => {
        setLoading(true);
        try {
            const res = await apiPost<{ items: unknown }>(endpoint, {});
            setItems(extractItems(res.data?.items));
            setError('');
        } catch (err) {
            setError(err instanceof Error ? err.message : 'Không tải được danh sách.');
        } finally {
            setLoading(false);
        }
    }, [endpoint]);

    useEffect(() => {
        void load();
    }, [load]);

    const byKey = useMemo(() => new Map<ItemKey, ServerItem>(items.map((i) => [itemKey(i), i])), [items]);
    const browserItems = useMemo(
        () => new Map<ItemKey, BrowserItem>(items.map((i) => [itemKey(i), toBrowserItem(i)])),
        [items],
    );
    const starredKeys = useMemo(() => new Set<ItemKey>(items.filter((i) => i.starred).map(itemKey)), [items]);

    async function viewFile(file: FileItem) {
        try {
            const res = await apiPost<{ url?: string }>('/api/v1/getfile', { path: file.path.replace('files/', '') });
            if (res.success && res.data?.url) window.open(res.data.url, '_blank', 'noopener');
            else setError(res.message ?? 'Không lấy được link xem file.');
        } catch (err) {
            setError(err instanceof Error ? err.message : 'Đã có lỗi xảy ra.');
        }
    }

    /** Folders open in the main browser; Home has no folder URL yet, so this goes to the root view. */
    function openItem(item: Item) {
        if (isFile(item)) void viewFile(item);
        else router.visit('/');
    }

    async function toggleStar(keys: readonly ItemKey[]) {
        const starred = nextStarState(keys, starredKeys);
        try {
            for (const key of keys) await setStar(key, starred);
        } catch (err) {
            setError(err instanceof Error ? err.message : 'Đã có lỗi xảy ra.');
        }
        await load();
    }

    function onAction(action: BrowserAction, keys: readonly ItemKey[]) {
        if (action === 'open') {
            const item = byKey.get(keys[0]);
            if (item) openItem(item);
        } else if (action === 'star') {
            void toggleStar(keys);
        }
    }

    return (
        <div className="min-h-screen bg-gray-50 pb-16 pt-16 md:pb-0">
            <TopMenu />
            <div className="mx-auto max-w-7xl px-4 py-4">
                <main className="min-w-0 rounded-lg border border-gray-200 bg-white p-4">
                    <h1 className="mb-3 text-lg font-semibold">{title}</h1>
                    {error && <p className="mb-3 rounded bg-red-50 px-3 py-2 text-sm text-red-700">{error}</p>}
                    <BrowserShell
                        items={items as Item[]}
                        browserItems={browserItems}
                        loading={loading}
                        emptyPage={emptyPage}
                        onAction={onAction}
                        starredKeys={starredKeys}
                        listProps={{
                            isStarred: (item) => starredKeys.has(itemKey(item)),
                            onToggleStar: (item) => void toggleStar([itemKey(item)]),
                            onOpenFolder: openItem,
                            onViewFile: (file) => void viewFile(file),
                        }}
                    />
                </main>
            </div>
            <MobileNav view={navKey} onViewChange={() => router.visit('/')} />
        </div>
    );
}
