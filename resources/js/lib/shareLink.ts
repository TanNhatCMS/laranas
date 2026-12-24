import type { FileItem, Folder } from '../types/models';
import { apiPost, xsrfToken } from './api';

export const SHARE_LINK_INVALID = 'Liên kết chia sẻ không tồn tại hoặc đã hết hạn.';

export interface ShareLinkInfo {
    role: string;
    expires_at: string | null;
    block_download: boolean;
    can_download: boolean;
}

/** What `POST /api/v1/share/access` returns for a file link or one folder of a folder link. */
export type ShareAccess =
    | { type: 'file'; link: ShareLinkInfo; file: FileItem }
    | { type: 'folder'; link: ShareLinkInfo; folder: Folder; folders: Folder[]; files: FileItem[] };

/** Item shared by `token`; `folderId` opens a folder inside a shared folder. Throws with the server message. */
export async function fetchShareAccess(token: string, folderId?: number): Promise<ShareAccess> {
    const res = await apiPost<ShareAccess>(
        '/api/v1/share/access',
        folderId === undefined ? { token } : { token, folder_id: folderId },
    );
    if (res.success && res.data) return res.data;
    throw new Error(res.message ?? SHARE_LINK_INVALID);
}

/** Content of a shared file (`preview` shows it, `download` counts as a download). */
export async function fetchShareBlob(token: string, fileId: number, mode: 'preview' | 'download'): Promise<Blob> {
    const res = await fetch('/api/v1/share/content', {
        method: 'POST',
        credentials: 'same-origin',
        headers: { 'Content-Type': 'application/json', 'X-XSRF-TOKEN': xsrfToken() },
        body: JSON.stringify({ token, file_id: fileId, mode }),
    });
    if (!res.ok) {
        const body = (await res.json().catch(() => ({}))) as { message?: string };
        throw new Error(body.message ?? SHARE_LINK_INVALID);
    }
    return res.blob();
}
