// Thumbnails for the grid view. The endpoint is POST /api/v1/file/thumbnail ({ id }) and
// returns image bytes, so it cannot be an <img src>; the bytes are fetched and exposed as
// object URLs (Requirement 10.8).
import { useCallback, useEffect, useRef, useState } from 'react';
import { xsrfToken } from '../api';
import type { FileItem } from '../../types/models';

export async function fetchThumbnailBlob(id: number): Promise<Blob | null> {
    try {
        const res = await fetch('/api/v1/file/thumbnail', {
            method: 'POST',
            credentials: 'same-origin',
            headers: {
                'Content-Type': 'application/json',
                Accept: 'image/*',
                'X-XSRF-TOKEN': xsrfToken(),
            },
            body: JSON.stringify({ id }),
        });
        if (!res.ok) return null;
        const blob = await res.blob();
        return blob.type.startsWith('image/') ? blob : null;
    } catch {
        return null;
    }
}

/**
 * Returns a `thumbnailUrl` callback for MainList/ItemTile. Image files are fetched once;
 * until a thumbnail arrives (or when it fails) the callback returns null and the tile
 * shows the type icon.
 */
export function useThumbnails(files: readonly FileItem[], enabled: boolean): (file: FileItem) => string | null {
    const [urls, setUrls] = useState<ReadonlyMap<number, string>>(new Map());
    const requested = useRef(new Set<number>());
    const created = useRef(new Set<string>());

    useEffect(() => {
        if (!enabled) return;
        for (const file of files) {
            if (file.type !== 'image' || requested.current.has(file.id)) continue;
            requested.current.add(file.id);
            void fetchThumbnailBlob(file.id).then((blob) => {
                if (!blob) return;
                const url = URL.createObjectURL(blob);
                created.current.add(url);
                setUrls((prev) => new Map(prev).set(file.id, url));
            });
        }
    }, [files, enabled]);

    useEffect(() => {
        const toRevoke = created.current;
        return () => {
            for (const url of toRevoke) URL.revokeObjectURL(url);
            toRevoke.clear();
        };
    }, []);

    return useCallback((file: FileItem) => urls.get(file.id) ?? null, [urls]);
}
