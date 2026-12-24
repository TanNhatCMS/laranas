import type { OfficePreviewData } from '../types/officePreview';
import type { FileItem } from '../types/models';
import { apiPost } from './api';

export const OFFICE_PREVIEW_FAILED = 'Không tải được bản xem trước.';

async function requestPreview(path: string, body: Record<string, unknown>): Promise<OfficePreviewData> {
    const res = await apiPost<OfficePreviewData>(path, body);
    if (res.success && res.data) return res.data;
    throw new Error(res.message ?? OFFICE_PREVIEW_FAILED);
}

/** Loads the server-side preview of an Office, text, CSV or Markdown file; throws with the server's message. */
export function fetchOfficePreview(file: Pick<FileItem, 'id'>): Promise<OfficePreviewData> {
    return requestPreview('/api/v1/file/office-preview', { id: file.id });
}

/** Same preview through a share link (`fileId` is needed when the link shares a folder). */
export function fetchSharedPreview(token: string, fileId?: number): Promise<OfficePreviewData> {
    return requestPreview('/api/v1/share/preview', fileId === undefined ? { token } : { token, file_id: fileId });
}

/** Spreadsheet column label: 0 -> A, 25 -> Z, 26 -> AA. */
export function columnLabel(index: number): string {
    let label = '';
    let n = index + 1;
    while (n > 0) {
        const rem = (n - 1) % 26;
        label = String.fromCharCode(65 + rem) + label;
        n = Math.floor((n - 1) / 26);
    }
    return label;
}
