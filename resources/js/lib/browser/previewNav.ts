import type { PreviewFile } from './types-admission';

export type PreviewDirection = 'next' | 'previous';

/**
 * Step over `files` (files of the current folder, already in the current sort
 * order). Clamped at both ends. Returns the id of the target file, or null when
 * `currentId` is not in the list.
 */
export function stepPreview(
    files: readonly PreviewFile[],
    currentId: PreviewFile['id'],
    direction: PreviewDirection,
): PreviewFile['id'] | null {
    const i = files.findIndex((f) => f.id === currentId);
    if (i < 0) return null;
    const j = direction === 'next' ? Math.min(i + 1, files.length - 1) : Math.max(i - 1, 0);
    return files[j].id;
}
