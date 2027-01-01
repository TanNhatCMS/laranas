import { useCallback, useEffect, useState } from 'react';
import { apiPost } from '../lib/api';
import { expiryToIso } from '../lib/expiry';
import type { Item } from '../types/models';
import { isFile } from '../types/models';
import AccessPanel from './access/AccessPanel';

export interface ShareLinkInfo {
    id: number;
    role: string;
    expires_at: string | number | null;
    block_download: boolean;
    created_by_name?: string | null;
    created_at?: string;
}

interface ShareDialogProps {
    item: Item;
    onClose: () => void;
    /** Called after a link is created or revoked so shared indicators can refresh. */
    onChanged?: () => void;
}

/** Public URL of a link; the plain token only exists in the creation response. */
export function shareUrl(token: string): string {
    return `${window.location.origin}/s/${encodeURIComponent(token)}`;
}

export default function ShareDialog({ item, onClose, onChanged }: ShareDialogProps) {
    const shareableType = isFile(item) ? 'file' : 'folder';
    const target = { shareable_type: shareableType, shareable_id: item.id };
    const [links, setLinks] = useState<ShareLinkInfo[]>([]);
    const [role, setRole] = useState('viewer');
    const [expiry, setExpiry] = useState('');
    const [blockDownload, setBlockDownload] = useState(false);
    const [createdToken, setCreatedToken] = useState<string | null>(null);
    const [error, setError] = useState('');
    const [copied, setCopied] = useState(false);

    const load = useCallback(async () => {
        try {
            const res = await apiPost<{ share_links: ShareLinkInfo[] }>('/api/v1/share-links/list', {
                shareable_type: shareableType,
                shareable_id: item.id,
            });
            if (res.success && res.data) setLinks(res.data.share_links ?? []);
            else setError(res.message ?? 'Không tải được danh sách liên kết.');
        } catch (err) {
            setError(err instanceof Error ? err.message : 'Đã có lỗi xảy ra.');
        }
    }, [shareableType, item.id]);

    useEffect(() => {
        void load();
    }, [load]);

    async function create(event: React.FormEvent) {
        event.preventDefault();
        setError('');
        setCopied(false);
        try {
            const res = await apiPost<ShareLinkInfo & { token?: string }>('/api/v1/share-links/create', {
                ...target,
                role,
                expires_at: expiryToIso(expiry),
                block_download: blockDownload,
            });
            if (res.success && res.data) {
                setCreatedToken(res.data.token ?? null);
                onChanged?.();
                await load();
            } else {
                setCreatedToken(null);
                setError(res.message ?? 'Không tạo được liên kết.');
            }
        } catch (err) {
            setError(err instanceof Error ? err.message : 'Đã có lỗi xảy ra.');
        }
    }

    async function revoke(id: number) {
        setError('');
        try {
            const res = await apiPost('/api/v1/share-links/revoke', { id });
            if (res.success) {
                // The plain token belongs to a single creation response; drop it on any change.
                setCreatedToken(null);
                onChanged?.();
                await load();
            } else setError(res.message ?? 'Không thu hồi được liên kết.');
        } catch (err) {
            setError(err instanceof Error ? err.message : 'Đã có lỗi xảy ra.');
        }
    }

    async function copy() {
        if (!createdToken) return;
        try {
            await navigator.clipboard.writeText(shareUrl(createdToken));
            setCopied(true);
        } catch {
            setError('Không sao chép được liên kết.');
        }
    }

    return (
        <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/40" data-testid="share-backdrop">
            <div
                role="dialog"
                aria-label={`Chia sẻ ${item.name}`}
                className="max-h-[90vh] w-full max-w-2xl overflow-y-auto rounded-lg bg-white p-4 shadow-xl"
            >
                <h2 className="mb-3 text-lg font-semibold">Chia sẻ “{item.name}”</h2>
                <AccessPanel type={shareableType} id={item.id} onChanged={onChanged} />
                <h3 className="mt-4 mb-1 border-t border-gray-200 pt-3 text-sm font-semibold">Liên kết công khai</h3>
                {error && <p className="mb-2 rounded bg-red-50 px-3 py-2 text-sm text-red-700">{error}</p>}
                <form onSubmit={create} className="mb-3 flex flex-wrap items-end gap-2 text-sm">
                    <label className="flex flex-col">
                        Quyền
                        <select
                            value={role}
                            onChange={(e) => setRole(e.target.value)}
                            className="rounded-md border border-gray-300 px-2 py-1.5"
                        >
                            <option value="viewer">Người xem</option>
                            <option value="editor">Người sửa</option>
                        </select>
                    </label>
                    <label className="flex flex-col">
                        Hết hạn
                        <input
                            type="datetime-local"
                            value={expiry}
                            onChange={(e) => setExpiry(e.target.value)}
                            className="rounded-md border border-gray-300 px-2 py-1.5"
                        />
                    </label>
                    <label className="flex items-center gap-1">
                        <input
                            type="checkbox"
                            checked={blockDownload}
                            onChange={(e) => setBlockDownload(e.target.checked)}
                        />
                        Chặn tải xuống
                    </label>
                    <button type="submit" className="rounded-md bg-blue-600 px-3 py-1.5 font-medium text-white">
                        Tạo liên kết
                    </button>
                </form>
                <div className="mb-3 flex items-center gap-2 text-sm">
                    <button
                        type="button"
                        disabled={!createdToken}
                        onClick={() => void copy()}
                        className="rounded-md bg-gray-200 px-3 py-1.5 disabled:opacity-50"
                    >
                        Sao chép liên kết
                    </button>
                    {createdToken ? (
                        <span className="text-xs text-gray-600">
                            {copied ? 'Đã sao chép.' : 'Chỉ hiển thị một lần.'}
                        </span>
                    ) : (
                        <span className="text-xs text-gray-400">Chỉ sao chép được ngay sau khi tạo.</span>
                    )}
                </div>
                <h3 className="text-sm font-semibold">Liên kết đang hoạt động</h3>
                {links.length === 0 ? (
                    <p className="text-xs text-gray-400">Chưa có liên kết nào.</p>
                ) : (
                    <ul className="divide-y text-sm" aria-label="Liên kết chia sẻ">
                        {links.map((l) => (
                            <li key={l.id} className="flex items-center justify-between py-1">
                                <span>
                                    {l.role === 'editor' ? 'Người sửa' : 'Người xem'}
                                    {l.expires_at ? ` · hết hạn ${String(l.expires_at)}` : ' · không hết hạn'}
                                    {l.block_download ? ' · chặn tải' : ''}
                                </span>
                                <button
                                    type="button"
                                    className="text-xs text-red-600"
                                    onClick={() => void revoke(l.id)}
                                >
                                    Thu hồi
                                </button>
                            </li>
                        ))}
                    </ul>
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
