import { usePage } from '@inertiajs/react';
import { useCallback, useEffect, useRef, useState } from 'react';
import BrowserShell from '../components/BrowserShell';
import MobileNav from '../components/MobileNav';
import { CaretDownOutlined, FolderAddOutlined, LinkOutlined, UploadOutlined } from '@ant-design/icons';
import { Dropdown } from 'antd';
import DriveFilterBar from '../components/drive/DriveFilterBar';
import InfoPanel, { toInfoItem, useInfoPanel } from '../components/drive/InfoPanel';
import DriveLayout, { type NewAction } from '../components/drive/DriveLayout';
import ShareDialog from '../components/ShareDialog';
import VersionHistory from '../components/VersionHistory';
import PermissionDialog from '../components/PermissionDialog';
import UploadMenu from '../components/UploadMenu';
import { useChangeFeed } from '../components/useChangeFeed';
import { useUploadFlow } from '../components/useUploadFlow';
import { fromFileList } from '../lib/browser/uploadFlow';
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

interface DriveParams {
    folder: number | null;
    /** File to open in the preview once its folder is loaded. */
    preview: number | null;
    trash: boolean;
    action: NewAction | null;
}

/** `?folder=<id>` opens that folder, `?preview=<file id>` previews a file in it, `?view=trash` the trash, `?new=folder|upload|link` the create form. */
export function readDriveParams(search: string): DriveParams {
    const params = new URLSearchParams(search);
    const folder = Number(params.get('folder'));
    const preview = Number(params.get('preview'));
    const action = params.get('new');
    return {
        folder: Number.isInteger(folder) && folder > 0 ? folder : null,
        preview: Number.isInteger(preview) && preview > 0 ? preview : null,
        trash: params.get('view') === 'trash',
        action: action === 'folder' || action === 'upload' || action === 'link' ? action : null,
    };
}

interface MyDriveProps {
    /**
     * Opens the share dialog for one item (ShareDialog arrives with task 14.3). `onChanged`
     * refreshes the shared indicators after links are created or revoked.
     */
    onShare?: (item: Item, onChanged: () => void) => void;
}

export default function MyDrive({ onShare }: MyDriveProps = {}) {
    const [params] = useState(() => readDriveParams(typeof window === 'undefined' ? '' : window.location.search));
    const { auth } = usePage<SharedProps>().props;
    const user = auth.user;
    const isAdmin = user?.username === 'admin';

    const [current, setCurrent] = useState<FolderDetail | null>(null);
    const [breadcrumb, setBreadcrumb] = useState<Folder[]>([]);
    const [folderShortcuts, setFolderShortcuts] = useState<Folder[]>([]);
    const [fileShortcuts, setFileShortcuts] = useState<FileItem[]>([]);
    const [isLoading, setIsLoading] = useState(true);
    const [message, setMessage] = useState('');
    const [error, setError] = useState('');
    const [view, setView] = useState<View>(params.trash ? 'trash' : 'main');
    const [search, setSearch] = useState('');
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
    const [shareTarget, setShareTarget] = useState<{ item: Item; onChanged: () => void } | null>(null);
    const [versionFile, setVersionFile] = useState<FileItem | null>(null);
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
            if (folders.length > 0 && !current) {
                await chooseFolder(params.folder ?? folders[0].id);
                // chooseFolder clears the preview, so open the requested file after it.
                if (params.preview) setPreviewId(params.preview);
            }
        } catch (err) {
            showError(err);
        }
    }, [chooseFolder, current, params.folder]);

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
        const onChanged = () => void refreshShared(shareableKeysRef.current);
        if (onShare) onShare(item, onChanged);
        else setShareTarget({ item, onChanged });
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

    function changeFilters(next: BrowserFilters) {
        setFilters(next);
        void runSearch(search, next);
    }

    function openManageUsers(folder: Folder) {
        setManageFolder(folder);
        setView('permissions');
    }

    const allItems: Item[] = current ? [...(current.children ?? []), ...(current.files ?? [])] : [];
    const filtered = allItems;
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
    // Another tab, device or user changed this folder: reload it.
    useChangeFeed(view === 'main' && current ? current.id : null, () => void refreshRef.current());

    const [infoOpen, setInfoOpen] = useInfoPanel();
    const [selectedItem, setSelectedItem] = useState<Item | null>(null);

    const newFilesRef = useRef<HTMLInputElement>(null);
    function startNew(action: NewAction) {
        setView('main');
        if (!canCreate) {
            setError('Bạn không có quyền tạo mục trong thư mục này.');
            return;
        }
        if (action === 'folder') setShowNewFolder(true);
        else if (action === 'upload') newFilesRef.current?.click();
        else {
            setUploadKind('link');
            setShowUpload(true);
        }
    }

    // `?new=` from another page: run it once the folder (and its permissions) is loaded.
    const pendingAction = useRef(params.action);
    useEffect(() => {
        if (!current || !pendingAction.current) return;
        const action = pendingAction.current;
        pendingAction.current = null;
        // A file picker needs a user gesture, so `?new=upload` opens the upload form instead.
        if (action === 'upload' && canCreate) {
            setUploadKind('file');
            setShowUpload(true);
        } else {
            startNew(action);
        }
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, [current]);

    return (
        <DriveLayout
            infoPanel={
                infoOpen && view === 'main' ? (
                    <InfoPanel
                        item={selectedItem ? toInfoItem({ ...selectedItem, location: current?.name }) : null}
                        context={{
                            id: current?.id ?? null,
                            name: breadcrumb.length > 1 ? (current?.name ?? 'Drive của tôi') : 'Drive của tôi',
                        }}
                        currentUserId={user?.id}
                        thumbnailUrl={selectedItem && isFile(selectedItem) ? thumbnailUrl(selectedItem) : null}
                        onClose={() => setInfoOpen(false)}
                        onManageAccess={
                            selectedItem
                                ? isFile(selectedItem)
                                    ? () => shareItem(selectedItem)
                                    : () => openManageUsers(selectedItem)
                                : undefined
                        }
                    />
                ) : undefined
            }
            active={view === 'trash' ? 'trash' : 'my-drive'}
            onNew={startNew}
            onTrash={() => setView('trash')}
            currentFolderId={view === 'main' ? current?.id : null}
            onOpenFolder={(id) => void chooseFolder(id)}
            search={{
                value: search,
                onChange: setSearch,
                onSubmit: (text) => void runSearch(text, filters),
                placeholder: 'Tìm trong thư mục',
            }}
            mobileNav={
                <MobileNav
                    view={view}
                    onViewChange={(v) => {
                        if (v === 'trash') setView('trash');
                        else if (v === 'permissions' && manageFolder) setView('permissions');
                        else setView('main');
                    }}
                />
            }
            sidebarExtra={
                <div aria-label="Lối tắt">
                    <h2 className="mb-2 px-4 text-sm font-semibold text-gray-700">Lối tắt</h2>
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
                </div>
            }
        >
            <input
                ref={newFilesRef}
                type="file"
                multiple
                hidden
                data-testid="new-files-input"
                onChange={(e) => {
                    if (e.target.files && e.target.files.length > 0) void uploads.start(fromFileList(e.target.files));
                    e.target.value = '';
                }}
            />
            <div>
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
                    <PermissionDialog
                        folder={manageFolder}
                        currentUserId={user?.id}
                        isSystemAdmin={isAdmin}
                        onBack={() => setView('main')}
                        onChanged={() => void refresh()}
                    />
                ) : (
                    <>
                        <BrowserShell
                            infoOpen={infoOpen}
                            onInfoOpenChange={setInfoOpen}
                            onSelectedItemChange={setSelectedItem}
                            title={
                                <Dropdown
                                    trigger={['click']}
                                    menu={{
                                        items: [
                                            {
                                                key: 'folder',
                                                icon: <FolderAddOutlined />,
                                                label: 'Thư mục mới',
                                                onClick: () => startNew('folder'),
                                            },
                                            { type: 'divider' },
                                            {
                                                key: 'upload',
                                                icon: <UploadOutlined />,
                                                label: 'Tải tệp lên',
                                                onClick: () => startNew('upload'),
                                            },
                                            {
                                                key: 'link',
                                                icon: <LinkOutlined />,
                                                label: 'Thêm liên kết',
                                                onClick: () => startNew('link'),
                                            },
                                        ],
                                    }}
                                >
                                    <button
                                        type="button"
                                        className="flex items-center gap-2 rounded-full px-3 py-1 text-2xl font-normal text-gray-800 hover:bg-gray-100"
                                    >
                                        Drive của tôi
                                        <CaretDownOutlined className="text-base" />
                                    </button>
                                </Dropdown>
                            }
                            subheader={
                                <>
                                    <div className="mb-3">
                                        <DriveFilterBar filters={filters} onChange={changeFilters} />
                                    </div>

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
                                </>
                            }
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
                                const extra: { label: string; run: () => void }[] = [
                                    { label: 'Lối tắt', run: () => void toggleShortcut(item) },
                                ];
                                if (!isFile(item) && browserItems.get(keys[0])?.permissions.canEdit) {
                                    extra.push({ label: 'Quyền', run: () => openManageUsers(item) });
                                }
                                if (isFile(item)) {
                                    extra.push({ label: 'Phiên bản', run: () => setVersionFile(item) });
                                }
                                return extra;
                            }}
                            listProps={{
                                currentUserId: user?.id,
                                sharedIndicator: (item) => sharedKeys.has(itemKey(item)),
                                isStarred: (item) => starredKeys.has(itemKey(item)),
                                onToggleStar: (item) => void toggleStar([itemKey(item)]),
                                onShare: shareItem,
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
            </div>
            {shareTarget && (
                <ShareDialog
                    item={shareTarget.item}
                    onChanged={shareTarget.onChanged}
                    onClose={() => setShareTarget(null)}
                />
            )}
            {versionFile && (
                <VersionHistory
                    file={versionFile}
                    canEdit={isAdmin || (versionFile.permissions?.update ?? openFolderEditable)}
                    onClose={() => setVersionFile(null)}
                    onRestored={() => void refresh()}
                    onDownload={(f) => void viewFile(f)}
                />
            )}
        </DriveLayout>
    );
}
