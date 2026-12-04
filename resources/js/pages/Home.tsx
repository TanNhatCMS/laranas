import { usePage } from '@inertiajs/react';
import { useCallback, useEffect, useRef, useState } from 'react';
import BrowserShell from '../components/BrowserShell';
import MobileNav from '../components/MobileNav';
import FilterChips from '../components/FilterChips';
import SearchOptionsMenu from '../components/SearchOptionsMenu';
import TopMenu from '../components/TopMenu';
import UploadMenu from '../components/UploadMenu';
import { useUploadFlow } from '../components/useUploadFlow';
import TrashList from './TrashList';
import { apiPost, apiUpload } from '../lib/api';
import { summariseBulk } from '../lib/browser/bulk';
import { buildFilterChips, searchRequestBody } from '../lib/browser/filters';
import type { BrowserFilters } from '../lib/browser/types-admission';
import { itemKey, type ItemKey } from '../lib/browser/selection';
import { useThumbnails } from '../lib/browser/thumbnails';
import { fetchSharedKeys, fetchStarredKeys, nextStarState, setStar } from '../lib/browser/starShare';
import type { BrowserAction, BrowserItem, BulkFailure, DropTarget } from '../components/browserTypes';
import { toBrowserItem } from '../components/mainListTypes';
import type { FileItem, Folder, Item, SharedProps } from '../types/models';
import { isFile } from '../types/models';

type View = 'main' | 'trash' | 'shortcuts' | 'permissions';

interface FolderDetail {
    id: number;
    name: string;
    parent: Folder | null;
    children: Folder[];
    files: FileItem[];
    members?: unknown;
}

function pageItems(value: unknown): Folder[] {
    if (Array.isArray(value)) return value as Folder[];
    if (value && typeof value === 'object' && Array.isArray((value as { data?: unknown }).data)) {
        return (value as { data: Folder[] }).data;
    }
    return [];
}

interface HomeProps {
    /**
     * Opens the share dialog for one item (ShareDialog arrives with task 14.3). `onChanged`
     * refreshes the shared indicators after links are created or revoked.
     */
    onShare?: (item: Item, onChanged: () => void) => void;
}

export default function Home({ onShare }: HomeProps = {}) {
    const { auth } = usePage<SharedProps>().props;
    const user = auth.user;
    const isAdmin = user?.username === 'admin';

    const [myFolders, setMyFolders] = useState<Folder[]>([]);
    const [current, setCurrent] = useState<FolderDetail | null>(null);
    const [breadcrumb, setBreadcrumb] = useState<Folder[]>([]);
    const [folderShortcuts, setFolderShortcuts] = useState<Folder[]>([]);
    const [fileShortcuts, setFileShortcuts] = useState<FileItem[]>([]);
    const [isLoading, setIsLoading] = useState(true);
    const [message, setMessage] = useState('');
    const [error, setError] = useState('');
    const [view, setView] = useState<View>('main');
    const [search, setSearch] = useState('');
    const [filter, setFilter] = useState<'all' | 'file' | 'folder'>('all');
    const [filters, setFilters] = useState<BrowserFilters>({});
    const [showNewFolder, setShowNewFolder] = useState(false);
    const [newFolderName, setNewFolderName] = useState('');
    const [showUpload, setShowUpload] = useState(false);
    const [uploadKind, setUploadKind] = useState<'file' | 'link'>('file');
    const [uploadName, setUploadName] = useState('');
    const [uploadType, setUploadType] = useState('file');
    const [uploadLink, setUploadLink] = useState('');
    const [renamingKey, setRenamingKey] = useState<ItemKey | null>(null);
    const [clipboard, setClipboard] = useState<{
        mode: 'cut' | 'copy';
        entries: { key: ItemKey; name: string }[];
    } | null>(null);
    const [bulkResult, setBulkResult] = useState<{ appliedCount: number; failures: readonly BulkFailure[] } | null>(
        null,
    );
    const [manageFolder, setManageFolder] = useState<Folder | null>(null);
    const [members, setMembers] = useState<{
        admin: { id: number; name: string }[];
        editors: { id: number; name: string }[];
        viewers: { id: number; name: string }[];
    } | null>(null);
    const [allUsers, setAllUsers] = useState<{ id: number; name: string; username: string }[]>([]);
    const [addUserId, setAddUserId] = useState('');
    const [addRole, setAddRole] = useState('viewer');
    const fileInputRef = useRef<HTMLInputElement>(null);
    const [starredKeys, setStarredKeys] = useState<ReadonlySet<ItemKey>>(new Set());
    const [sharedKeys, setSharedKeys] = useState<ReadonlySet<ItemKey>>(new Set());
    const [previewId, setPreviewId] = useState<number | null>(null);

    const showError = (err: unknown) => {
        setError(err instanceof Error ? err.message : 'Đã có lỗi xảy ra.');
    };

    const chooseFolder = useCallback(async (id: number) => {
        setIsLoading(true);
        setError('');
        setPreviewId(null);
        try {
            const res = await apiPost<{ folders: FolderDetail }>('/api/v1/folders', { id });
            if (!res.success || !res.data) {
                setError(res.message ?? 'Không lấy được thư mục.');
                return;
            }
            const detail = res.data.folders;
            setCurrent(detail);
            const crumbs: Folder[] = [detail as unknown as Folder];
            let parent = detail.parent;
            while (parent) {
                crumbs.push(parent);
                parent = parent.parent ?? null;
            }
            setBreadcrumb(crumbs.reverse());
            setView('main');
        } catch (err) {
            showError(err);
        } finally {
            setIsLoading(false);
        }
    }, []);

    const loadMyFolder = useCallback(async () => {
        try {
            const res = await apiPost<{ folders: unknown }>('/api/v1/auth/my-folder', {});
            const folders = pageItems(res.data?.folders);
            setMyFolders(folders);
            if (folders.length > 0 && !current) {
                await chooseFolder(folders[0].id);
            }
        } catch (err) {
            showError(err);
        }
    }, [chooseFolder, current]);

    const loadShortcuts = useCallback(async () => {
        try {
            const res = await apiPost<{ folders: Folder[]; files: FileItem[] }>('/api/v1/auth/my-shortcut', {});
            setFolderShortcuts(res.data?.folders ?? []);
            setFileShortcuts(res.data?.files ?? []);
        } catch {
            // Loi tat khong co thi bo qua, khong chan trang chinh.
        }
    }, []);

    useEffect(() => {
        void loadMyFolder();
        void loadShortcuts();
    }, [loadMyFolder, loadShortcuts]);

    async function refresh() {
        if (current) await chooseFolder(current.id);
        await loadMyFolder();
        await loadShortcuts();
    }

    async function createFolder(event: React.FormEvent) {
        event.preventDefault();
        if (!current) return;
        try {
            const res = await apiPost('/api/v1/folders/create', {
                name: newFolderName,
                id: current.id,
            });
            if (res.success) {
                setNewFolderName('');
                setShowNewFolder(false);
                setMessage('Đã tạo thư mục.');
                await refresh();
            } else {
                setError(res.message ?? 'Không tạo được thư mục.');
            }
        } catch (err) {
            showError(err);
        }
    }

    async function upload(event: React.FormEvent) {
        event.preventDefault();
        if (!current) return;
        try {
            const form = new FormData();
            form.append('folder_id', String(current.id));
            form.append('type', uploadType);
            if (uploadKind === 'file') {
                const files = fileInputRef.current?.files;
                if (!files || files.length === 0) {
                    setError('Chưa chọn tập tin.');
                    return;
                }
                for (const f of files) form.append('files[]', f);
                form.append('name', uploadName || files[0].name);
                form.append('path', '_');
            } else {
                form.append('name', uploadName);
                form.append('path', uploadLink);
                form.append('size', '0');
            }
            const res = await apiUpload('/api/v1/file/upload', form);
            if (res.success) {
                setShowUpload(false);
                setUploadName('');
                setUploadLink('');
                setMessage('Tải lên thành công!');
                await refresh();
            } else {
                setError(res.message ?? 'Tải lên thất bại.');
            }
        } catch (err) {
            showError(err);
        }
    }

    async function renameItemTo(item: Item, name: string) {
        setRenamingKey(null);
        try {
            const path = isFile(item) ? '/api/v1/file/update' : '/api/v1/folders/update';
            const body: Record<string, unknown> = { id: item.id, name };
            if (!isFile(item)) {
                body.permission = (item.permission as string) ?? 'read';
            }
            const res = await apiPost(path, body);
            if (res.success) {
                setMessage('Đã đổi tên.');
                await refresh();
            } else {
                setError(res.message ?? 'Không đổi tên được.');
            }
        } catch (err) {
            showError(err);
        }
    }

    /** Runs one request per item and keeps the successes; failures are listed with their reason. */
    async function runBulk(
        entries: { key: ItemKey; name: string }[],
        request: (key: ItemKey) => Promise<{ success: boolean; message?: string }>,
        done: string,
    ) {
        const results = [];
        for (const entry of entries) {
            const id = Number(entry.key.split(':')[1]);
            try {
                const res = await request(entry.key);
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
        if (summary.failures.length > 0)
            setBulkResult({ appliedCount: summary.applied.length, failures: summary.failures });
        else setMessage(done);
        await refresh();
    }

    async function deleteKeys(keys: readonly ItemKey[]) {
        const entries = keys.map((key) => ({ key, name: byKey.get(key)?.name ?? key }));
        await runBulk(
            entries,
            (key) =>
                apiPost(key.startsWith('file:') ? '/api/v1/file/delete' : '/api/v1/folders/delete', {
                    id: Number(key.split(':')[1]),
                }),
            'Đã chuyển vào thùng rác.',
        );
    }

    /** Move through the existing update endpoints: `folder_id` is the new parent. */
    async function moveEntries(entries: { key: ItemKey; name: string }[], targetFolderId: number) {
        await runBulk(
            entries,
            (key) =>
                apiPost(key.startsWith('file:') ? '/api/v1/file/update' : '/api/v1/folders/update', {
                    id: Number(key.split(':')[1]),
                    name: entries.find((e) => e.key === key)?.name,
                    folder_id: targetFolderId,
                }),
            'Đã di chuyển.',
        );
    }

    function dropItems(keys: readonly ItemKey[], target: DropTarget) {
        void moveEntries(
            keys.map((key) => ({ key, name: byKey.get(key)?.name ?? '' })),
            target.folderId,
        );
    }

    function pasteHere() {
        if (!clipboard || !current) return;
        if (clipboard.mode === 'copy') {
            // The backend has no copy endpoint yet; only moving (cut) is available.
            setError('Sao chép chưa được máy chủ hỗ trợ. Hãy dùng Cắt rồi Dán để di chuyển.');
            return;
        }
        const entries = clipboard.entries;
        setClipboard(null);
        void moveEntries(entries, current.id);
    }

    function runBrowserAction(action: BrowserAction, keys: readonly ItemKey[]) {
        const entries = keys.map((key) => ({ key, name: byKey.get(key)?.name ?? '' }));
        switch (action) {
            case 'open': {
                const item = byKey.get(keys[0]);
                if (item) {
                    if (isFile(item)) setPreviewId(item.id);
                    else void chooseFolder(item.id);
                }
                break;
            }
            case 'rename':
                setRenamingKey(keys[0] ?? null);
                break;
            case 'delete':
                void deleteKeys(keys);
                break;
            case 'cut':
            case 'copy':
                setClipboard({ mode: action, entries });
                break;
            case 'paste':
                pasteHere();
                break;
            case 'star':
                void toggleStar(keys);
                break;
            case 'share': {
                const item = keys.length === 1 ? byKey.get(keys[0]) : undefined;
                if (item) shareItem(item);
                else setError('Chọn một mục để chia sẻ.');
                break;
            }
            default:
                break;
        }
    }
    async function loadStarred() {
        try {
            setStarredKeys(await fetchStarredKeys());
        } catch {
            // The star marks are optional; the page works without them.
        }
    }

    /** Star the keys, or unstar them when all are already starred. */
    async function toggleStar(keys: readonly ItemKey[]) {
        const starred = nextStarState(keys, starredKeys);
        const entries = keys.map((key) => ({ key, name: byKey.get(key)?.name ?? '' }));
        const results = [];
        for (const entry of entries) {
            const id = Number(entry.key.split(':')[1]);
            try {
                const res = await setStar(entry.key, starred);
                results.push({ id, name: entry.name, ok: res.ok, reason: res.message });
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
        if (summary.failures.length > 0)
            setBulkResult({ appliedCount: summary.applied.length, failures: summary.failures });
        else setMessage(starred ? 'Đã gắn sao.' : 'Đã bỏ sao.');
        await loadStarred();
    }

    const refreshShared = useCallback(async (keys: readonly ItemKey[]) => {
        setSharedKeys(await fetchSharedKeys(keys));
    }, []);

    function shareItem(item: Item) {
        if (!onShare) return;
        onShare(item, () => void refreshShared(shareableKeysRef.current));
    }

    async function toggleShortcut(item: Item) {
        try {
            // Goc: folder -> {folder_id, shortcut}, file -> {file_id, shortcut}.
            const folder = !isFile(item);
            const listed = folder
                ? folderShortcuts.some((f) => f.id === item.id)
                : fileShortcuts.some((f) => f.id === item.id);
            const path = folder ? '/api/v1/folders/set-shortcut' : '/api/v1/file/set-shortcut';
            const body = folder ? { folder_id: item.id, shortcut: !listed } : { file_id: item.id, shortcut: !listed };
            const res = await apiPost(path, body);
            if (res.success) {
                setMessage(res.message ?? 'Đã cập nhật lối tắt.');
                await loadShortcuts();
            } else {
                setError(res.message ?? 'Không cập nhật được lối tắt.');
            }
        } catch (err) {
            showError(err);
        }
    }

    /** Signed URL used by PreviewPane to display or download a file. */
    const resolveFileUrl = useCallback(async (file: FileItem): Promise<string | null> => {
        if (file.type === 'link') return file.path;
        try {
            const res = await apiPost<{ url?: string }>('/api/v1/getfile', { path: file.path.replace('files/', '') });
            return res.success && res.data?.url ? res.data.url : null;
        } catch {
            return null;
        }
    }, []);

    async function viewFile(file: FileItem) {
        try {
            // Goc: FE strip `files/` truoc khi goi getfile; view prepend lai.
            const cleanPath = file.path.replace('files/', '');
            const res = await apiPost<{ url?: string }>('/api/v1/getfile', { path: cleanPath });
            if (res.success && res.data?.url) {
                window.open(res.data.url, '_blank', 'noopener');
            } else {
                setError(res.message ?? 'Không lấy được link xem file.');
            }
        } catch (err) {
            showError(err);
        }
    }

    async function runSearch(text: string, active: BrowserFilters) {
        const hasFilters = buildFilterChips(active).length > 0;
        if (!current || (!text.trim() && !hasFilters)) {
            if (current) await chooseFolder(current.id);
            return;
        }
        try {
            // Search text and filters go in the request body only, never the URL or history.
            const res = hasFilters
                ? await apiPost<{ files: FileItem[]; folders: Folder[] }>(
                      '/api/v1/file/search',
                      searchRequestBody(text, active),
                  )
                : await apiPost<{ files: FileItem[]; folders: Folder[] }>('/api/v1/folders/file-search', {
                      id: current.id,
                      name: text,
                  });
            if (res.success && res.data) {
                setCurrent((prev) =>
                    prev ? { ...prev, files: res.data!.files ?? [], children: res.data!.folders ?? [] } : prev,
                );
            }
        } catch (err) {
            showError(err);
        }
    }

    function searchInFolder(event: React.FormEvent) {
        event.preventDefault();
        return runSearch(search, filters);
    }

    function changeFilters(next: BrowserFilters) {
        setFilters(next);
        void runSearch(search, next);
    }

    async function openManageUsers(folder: Folder) {
        setManageFolder(folder);
        setView('permissions');
        try {
            const res = await apiPost<{
                admin: { id: number; name: string }[];
                editors: { id: number; name: string }[];
                viewers: { id: number; name: string }[];
            }>('/api/v1/admin/folder/list-user', { folder_id: folder.id });
            if (res.success && res.data) setMembers(res.data);
            const usersRes = await apiPost<{ users: { id: number; name: string; username: string }[] }>(
                '/api/v1/admin/list-user',
                { get_all: true },
            );
            const users = usersRes.data?.users ?? [];
            setAllUsers(users);
            if (users.length > 0) setAddUserId(String(users[0].id));
        } catch (err) {
            showError(err);
        }
    }

    async function addUserToFolder(event: React.FormEvent) {
        event.preventDefault();
        if (!manageFolder || !addUserId) return;
        try {
            const res = await apiPost('/api/v1/admin/folder/add-user', {
                authorization: [
                    {
                        user_id: Number(addUserId),
                        role: addRole,
                        folder_id: manageFolder.id,
                    },
                ],
            });
            if (res.success) {
                setMessage('Đã thêm người dùng vào thư mục.');
                await openManageUsers(manageFolder);
            } else {
                setError(res.message ?? 'Không thêm được người dùng.');
            }
        } catch (err) {
            showError(err);
        }
    }

    async function removeUserFromFolder(userId: number, role: string) {
        if (!manageFolder) return;
        if (!window.confirm('Gỡ người dùng này khỏi thư mục?')) return;
        try {
            const res = await apiPost('/api/v1/admin/folder/remove-user', {
                authorization: [{ user_id: userId, role, folder_id: manageFolder.id }],
            });
            if (res.success) {
                await openManageUsers(manageFolder);
            } else {
                setError(res.message ?? 'Không gỡ được người dùng.');
            }
        } catch (err) {
            showError(err);
        }
    }

    const allItems: Item[] = current ? [...(current.children ?? []), ...(current.files ?? [])] : [];
    const filtered = allItems.filter((item) => {
        if (filter === 'file' && !isFile(item)) return false;
        if (filter === 'folder' && isFile(item)) return false;
        return true;
    });
    const thumbnailUrl = useThumbnails(filtered.filter(isFile), view === 'main');
    const byKey = new Map<ItemKey, Item>(allItems.map((i) => [itemKey(i), i]));
    const browserItems = new Map<ItemKey, BrowserItem>(filtered.map((i) => [itemKey(i), toBrowserItem(i)]));
    const shareableKeys = filtered.filter((i) => toBrowserItem(i).permissions.canShare).map(itemKey);
    const shareableKeysRef = useRef<ItemKey[]>(shareableKeys);
    shareableKeysRef.current = shareableKeys;
    const shareableSignature = shareableKeys.join(',');
    useEffect(() => {
        void refreshShared(shareableKeysRef.current);
    }, [shareableSignature, refreshShared]);
    useEffect(() => {
        void loadStarred();
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, [current?.id]);

    const currentPerms =
        current && typeof current === 'object' ? ((current as unknown as Folder).permissions ?? null) : null;
    const canCreate = isAdmin || currentPerms?.create;
    const openFolderEditable = isAdmin || (currentPerms ? currentPerms.update : true);

    const refreshRef = useRef(refresh);
    refreshRef.current = refresh;
    const uploads = useUploadFlow({
        folderId: canCreate && current ? current.id : null,
        folderName: current?.name,
        existingNames: allItems.map((i) => i.name),
        onTransferCompleted: () => void refreshRef.current(),
    });

    return (
        <div className="min-h-screen bg-gray-50 pb-16 pt-16 md:pb-0">
            <TopMenu />
            <div className="mx-auto flex max-w-7xl gap-4 px-4 py-4">
                {/* Sidebar: folder cua toi + loi tat */}
                <aside className="hidden w-64 shrink-0 md:block">
                    <h2 className="mb-2 text-sm font-semibold text-gray-700">Thư mục của tôi</h2>
                    <ul className="space-y-1">
                        {myFolders.map((f) => (
                            <li key={f.id}>
                                <button
                                    type="button"
                                    onClick={() => void chooseFolder(f.id)}
                                    className={`w-full truncate rounded px-2 py-1.5 text-left text-sm hover:bg-gray-200 ${
                                        current?.id === f.id ? 'bg-blue-100 font-medium' : ''
                                    }`}
                                >
                                    📁 {f.name}
                                </button>
                            </li>
                        ))}
                    </ul>
                    <h2 className="mb-2 mt-6 text-sm font-semibold text-gray-700">Lối tắt</h2>
                    <ul className="space-y-1">
                        {folderShortcuts.map((f) => (
                            <li key={`sf-${f.id}`}>
                                <button
                                    type="button"
                                    onClick={() => void chooseFolder(f.id)}
                                    className="w-full truncate rounded px-2 py-1.5 text-left text-sm hover:bg-gray-200"
                                >
                                    ⭐ {f.name}
                                </button>
                            </li>
                        ))}
                        {fileShortcuts.map((f) => (
                            <li key={`sfile-${f.id}`}>
                                <button
                                    type="button"
                                    onClick={() => viewFile(f)}
                                    className="w-full truncate rounded px-2 py-1.5 text-left text-sm hover:bg-gray-200"
                                >
                                    ⭐ {f.name}
                                </button>
                            </li>
                        ))}
                        {folderShortcuts.length === 0 && fileShortcuts.length === 0 && (
                            <li className="text-xs text-gray-400">Chưa có lối tắt.</li>
                        )}
                    </ul>
                    <button
                        type="button"
                        onClick={() => setView('trash')}
                        className="mt-6 w-full rounded bg-gray-200 px-3 py-2 text-sm font-medium text-gray-700 hover:bg-gray-300"
                    >
                        🗑️ Thùng rác
                    </button>
                </aside>

                {/* Noi dung chinh */}
                <main className="min-w-0 flex-1 rounded-lg border border-gray-200 bg-white p-4">
                    {message && (
                        <p className="mb-3 rounded bg-green-50 px-3 py-2 text-sm text-green-700">
                            {message}
                            <button type="button" className="float-right" onClick={() => setMessage('')}>
                                ✕
                            </button>
                        </p>
                    )}
                    {error && (
                        <p className="mb-3 rounded bg-red-50 px-3 py-2 text-sm text-red-700">
                            {error}
                            <button type="button" className="float-right" onClick={() => setError('')}>
                                ✕
                            </button>
                        </p>
                    )}

                    {view === 'trash' ? (
                        <TrashList onBack={() => setView('main')} onChanged={() => void refresh()} />
                    ) : view === 'permissions' && manageFolder ? (
                        <section>
                            <h1 className="mb-3 text-lg font-semibold">Quyền thư mục: {manageFolder.name}</h1>
                            {members && (
                                <div className="mb-4 space-y-3">
                                    {(
                                        [
                                            ['admin', members.admin],
                                            ['editor', members.editors],
                                            ['viewer', members.viewers],
                                        ] as const
                                    ).map(([role, users]) => (
                                        <div key={role}>
                                            <h3 className="text-sm font-semibold capitalize">{role}</h3>
                                            {users.length === 0 ? (
                                                <p className="text-xs text-gray-400">Không có.</p>
                                            ) : (
                                                <ul className="divide-y">
                                                    {users.map((u) => (
                                                        <li
                                                            key={u.id}
                                                            className="flex items-center justify-between py-1 text-sm"
                                                        >
                                                            <span>
                                                                {u.name} (id {u.id})
                                                            </span>
                                                            <button
                                                                type="button"
                                                                className="text-xs text-red-600"
                                                                onClick={() => void removeUserFromFolder(u.id, role)}
                                                            >
                                                                Gỡ
                                                            </button>
                                                        </li>
                                                    ))}
                                                </ul>
                                            )}
                                        </div>
                                    ))}
                                </div>
                            )}
                            <form onSubmit={addUserToFolder} className="flex flex-wrap gap-2">
                                <select
                                    value={addUserId}
                                    onChange={(e) => setAddUserId(e.target.value)}
                                    className="rounded-md border border-gray-300 px-2 py-1.5 text-sm"
                                >
                                    {allUsers.map((u) => (
                                        <option key={u.id} value={u.id}>
                                            {u.name} ({u.username})
                                        </option>
                                    ))}
                                </select>
                                <select
                                    value={addRole}
                                    onChange={(e) => setAddRole(e.target.value)}
                                    className="rounded-md border border-gray-300 px-2 py-1.5 text-sm"
                                >
                                    <option value="admin">admin</option>
                                    <option value="editor">editor</option>
                                    <option value="viewer">viewer</option>
                                </select>
                                <button
                                    type="submit"
                                    className="rounded-md bg-blue-600 px-3 py-1.5 text-sm font-medium text-white"
                                >
                                    Thêm vào thư mục
                                </button>
                                <button
                                    type="button"
                                    onClick={() => setView('main')}
                                    className="rounded-md bg-gray-200 px-3 py-1.5 text-sm"
                                >
                                    Quay lại
                                </button>
                            </form>
                        </section>
                    ) : (
                        <>
                            <div className="mb-3 flex flex-wrap items-center gap-2">
                                <form onSubmit={searchInFolder} className="flex gap-2">
                                    <input
                                        value={search}
                                        onChange={(e) => setSearch(e.target.value)}
                                        placeholder="Tìm trong thư mục…"
                                        className="rounded-md border border-gray-300 px-3 py-1.5 text-sm"
                                    />
                                    <button type="submit" className="rounded-md bg-gray-200 px-3 py-1.5 text-sm">
                                        Tìm
                                    </button>
                                </form>
                                <select
                                    value={filter}
                                    onChange={(e) => setFilter(e.target.value as 'all' | 'file' | 'folder')}
                                    className="rounded-md border border-gray-300 px-2 py-1.5 text-sm"
                                >
                                    <option value="all">Tất cả</option>
                                    <option value="file">Tập tin</option>
                                    <option value="folder">Thư mục</option>
                                </select>
                                <SearchOptionsMenu filters={filters} onChange={changeFilters} />
                            </div>
                            <FilterChips filters={filters} onChange={changeFilters} />

                            {showNewFolder && (
                                <form
                                    onSubmit={createFolder}
                                    className="mb-3 flex gap-2 rounded border border-gray-200 bg-gray-50 p-3"
                                >
                                    <input
                                        value={newFolderName}
                                        onChange={(e) => setNewFolderName(e.target.value)}
                                        placeholder="Tên thư mục mới"
                                        required
                                        autoFocus
                                        className="flex-1 rounded-md border border-gray-300 px-3 py-1.5 text-sm"
                                    />
                                    <button
                                        type="submit"
                                        className="rounded-md bg-blue-600 px-3 py-1.5 text-sm font-medium text-white"
                                    >
                                        Tạo
                                    </button>
                                </form>
                            )}

                            {showUpload && (
                                <form
                                    onSubmit={upload}
                                    className="mb-3 space-y-2 rounded border border-gray-200 bg-gray-50 p-3"
                                >
                                    <div className="flex gap-4 text-sm">
                                        <label className="flex items-center gap-1">
                                            <input
                                                type="radio"
                                                checked={uploadKind === 'file'}
                                                onChange={() => setUploadKind('file')}
                                            />
                                            Tập tin
                                        </label>
                                        <label className="flex items-center gap-1">
                                            <input
                                                type="radio"
                                                checked={uploadKind === 'link'}
                                                onChange={() => setUploadKind('link')}
                                            />
                                            Link
                                        </label>
                                    </div>
                                    <input
                                        value={uploadName}
                                        onChange={(e) => setUploadName(e.target.value)}
                                        placeholder="Tên hiển thị"
                                        className="w-full rounded-md border border-gray-300 px-3 py-1.5 text-sm"
                                    />
                                    {uploadKind === 'file' ? (
                                        <>
                                            <input
                                                ref={fileInputRef}
                                                type="file"
                                                multiple
                                                className="block w-full text-sm"
                                            />
                                            <select
                                                value={uploadType}
                                                onChange={(e) => setUploadType(e.target.value)}
                                                className="rounded-md border border-gray-300 px-2 py-1.5 text-sm"
                                            >
                                                <option value="file">file</option>
                                                <option value="image">image</option>
                                                <option value="video">video</option>
                                                <option value="audio">audio</option>
                                                <option value="document">document</option>
                                                <option value="link">link</option>
                                            </select>
                                        </>
                                    ) : (
                                        <input
                                            value={uploadLink}
                                            onChange={(e) => setUploadLink(e.target.value)}
                                            placeholder="https://…"
                                            required
                                            className="w-full rounded-md border border-gray-300 px-3 py-1.5 text-sm"
                                        />
                                    )}
                                    <button
                                        type="submit"
                                        className="rounded-md bg-green-600 px-3 py-1.5 text-sm font-medium text-white"
                                    >
                                        Tải lên
                                    </button>
                                </form>
                            )}

                            {uploads.dialogs}
                            <BrowserShell
                                items={filtered}
                                browserItems={browserItems}
                                loading={isLoading}
                                emptyPage="home"
                                breadcrumb={breadcrumb.map((b) => ({ folderId: b.id, name: b.name }))}
                                onNavigate={(id) => {
                                    if (id !== null) void chooseFolder(id);
                                }}
                                clipboardHasItems={clipboard !== null}
                                openFolderEditable={openFolderEditable}
                                uploadMenu={
                                    canCreate ? (
                                        <UploadMenu
                                            onFiles={(c) => void uploads.start(c)}
                                            onAddLink={() => {
                                                setUploadKind('link');
                                                setShowUpload(true);
                                            }}
                                        />
                                    ) : undefined
                                }
                                onExternalDrop={canCreate ? (dt) => void uploads.handleDrop(dt) : undefined}
                                onNewFolder={canCreate ? () => setShowNewFolder((v) => !v) : undefined}
                                onAction={runBrowserAction}
                                previewFileId={previewId}
                                onPreviewChange={setPreviewId}
                                resolveFileUrl={resolveFileUrl}
                                starredKeys={starredKeys}
                                onDropItems={dropItems}
                                bulkResult={bulkResult}
                                onBulkResultClose={() => setBulkResult(null)}
                                extraMenuItems={(keys) => {
                                    const item = keys.length === 1 ? byKey.get(keys[0]) : undefined;
                                    if (!item) return [];
                                    const extra = [{ label: 'Lối tắt', run: () => void toggleShortcut(item) }];
                                    if (!isFile(item) && browserItems.get(keys[0])?.permissions.canEdit) {
                                        extra.push({ label: 'Quyền', run: () => void openManageUsers(item) });
                                    }
                                    return extra;
                                }}
                                listProps={{
                                    sharedIndicator: (item) => sharedKeys.has(itemKey(item)),
                                    isStarred: (item) => starredKeys.has(itemKey(item)),
                                    onToggleStar: (item) => void toggleStar([itemKey(item)]),
                                    onShare: onShare ? shareItem : undefined,
                                    onOpenFolder: (f) => void chooseFolder(f.id),
                                    onViewFile: (f) => setPreviewId(f.id),
                                    thumbnailUrl,
                                    renamingKey,
                                    onRenameCommit: (item, name) => void renameItemTo(item, name),
                                    onRenameCancel: () => setRenamingKey(null),
                                    getAncestry: () => breadcrumb.map((b) => `folder:${b.id}`),
                                    onDropRejected: (reason) =>
                                        setError(
                                            reason === 'no-edit-rights'
                                                ? 'Bạn không có quyền ghi vào thư mục này.'
                                                : 'Không thể thả mục vào chính nó hoặc thư mục con của nó.',
                                        ),
                                }}
                            />
                            {view === 'shortcuts' && (
                                <p className="mt-4 text-xs text-gray-400">
                                    Lối tắt nằm ở cột bên trái (màn hình lớn) — chọn một mục để mở.
                                </p>
                            )}
                        </>
                    )}
                </main>
            </div>
            <MobileNav
                view={view}
                onViewChange={(v) => {
                    if (v === 'trash') setView('trash');
                    else if (v === 'permissions' && manageFolder) setView('permissions');
                    else setView('main');
                }}
            />
        </div>
    );
}
