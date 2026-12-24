import type { OfficePreviewData } from '../types/officePreview';
import type { FileItem } from '../types/models';
import { apiPost } from './api';

export const OFFICE_PREVIEW_FAILED = 'Không tải được bản xem trước.';

/** Loads the server-side preview of a docx/xlsx/pptx file; throws with the server's message on failure. */
export async function fetchOfficePreview(file: Pick<FileItem, 'id'>): Promise<OfficePreviewData> {
    const res = await apiPost<OfficePreviewData>('/api/v1/file/office-preview', { id: file.id });
    if (res.success && res.data) return res.data;
    throw new Error(res.message ?? OFFICE_PREVIEW_FAILED);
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
