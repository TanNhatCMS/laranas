import { router, usePage } from '@inertiajs/react';
import { useCallback, useEffect, useMemo, useState } from 'react';
import { apiPost } from '../lib/api';
import { itemKey, type ItemKey } from '../lib/browser/selection';
import { nextStarState, setStar } from '../lib/browser/starShare';
import type { FileItem, Item, SharedProps } from '../types/models';
import { isFile } from '../types/models';
import BrowserShell from './BrowserShell';
import type { BrowserAction, BrowserItem } from './browserTypes';
import type { EmptyStatePage } from './EmptyState';
import { toBrowserItem } from './mainListTypes';
import MobileNav from './MobileNav';
import DriveLayout from './drive/DriveLayout';
import InfoPanel, { toInfoItem, useInfoPanel } from './drive/InfoPanel';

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
    const currentUserId = usePage<SharedProps>().props.auth.user?.id;
    const [items, setItems] = useState<ServerItem[]>([]);
    const [infoOpen, setInfoOpen] = useInfoPanel();
    const [selectedItem, setSelectedItem] = useState<Item | null>(null);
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

    /** Folders open in Drive của tôi at that folder. */
    function openItem(item: Item) {
        if (isFile(item)) void viewFile(item);
        else router.visit(`/my-drive?folder=${item.id}`);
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
        <DriveLayout
            active={navKey}
            infoPanel={
                infoOpen ? (
                    <InfoPanel
                        item={selectedItem ? toInfoItem(selectedItem) : null}
                        currentUserId={currentUserId}
                        onClose={() => setInfoOpen(false)}
                    />
                ) : undefined
            }
            mobileNav={
                <MobileNav
                    view={navKey}
                    onViewChange={(v) => router.visit(v === 'trash' ? '/my-drive?view=trash' : '/my-drive')}
                />
            }
        >
            {error && <p className="mb-3 rounded bg-red-50 px-3 py-2 text-sm text-red-700">{error}</p>}
            <BrowserShell
                infoOpen={infoOpen}
                onInfoOpenChange={setInfoOpen}
                onSelectedItemChange={setSelectedItem}
                title={<h1 className="text-2xl font-normal text-gray-800">{title}</h1>}
                items={items as Item[]}
                browserItems={browserItems}
                loading={loading}
                emptyPage={emptyPage}
                onAction={onAction}
                starredKeys={starredKeys}
                listProps={{
                    currentUserId,
                    isStarred: (item) => starredKeys.has(itemKey(item)),
                    onToggleStar: (item) => void toggleStar([itemKey(item)]),
                    onOpenFolder: openItem,
                    onViewFile: (file) => void viewFile(file),
                }}
            />
        </DriveLayout>
    );
}
