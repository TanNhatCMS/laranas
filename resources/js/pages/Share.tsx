import { Head } from '@inertiajs/react';
import { useEffect, useState } from 'react';
import SharedFilePreview from '../components/SharedFilePreview';
import { convertBytes } from '../lib/api';
import { SHARE_LINK_INVALID, fetchShareAccess, type ShareAccess } from '../lib/shareLink';
import type { FileItem } from '../types/models';

export interface ShareProps {
    token: string;
}

type PageState =
    | { status: 'loading' }
    | { status: 'error'; message: string }
    | { status: 'ready'; access: ShareAccess };

/**
 * Public page of a share link (`/s/{token}`), no sign-in needed. A file link opens its preview; a folder
 * link lists the folder, opens subfolders inside it and previews its files. Everything goes through
 * the token-checked `POST /api/v1/share/*` endpoints.
 */
export default function Share({ token }: ShareProps) {
    const [folderId, setFolderId] = useState<number | undefined>(undefined);
    const [rootId, setRootId] = useState<number | null>(null);
    const [state, setState] = useState<PageState>({ status: 'loading' });
    const [selected, setSelected] = useState<FileItem | null>(null);

    useEffect(() => {
        let cancelled = false;
        setState({ status: 'loading' });
        fetchShareAccess(token, folderId)
            .then((access) => {
                if (cancelled) return;
                setState({ status: 'ready', access });
                if (access.type === 'folder' && folderId === undefined) setRootId(access.folder.id);
            })
            .catch((error: unknown) => {
                if (!cancelled)
                    setState({ status: 'error', message: error instanceof Error ? error.message : SHARE_LINK_INVALID });
            });
        return () => {
            cancelled = true;
        };
    }, [token, folderId]);

    function openFolder(id: number) {
        setSelected(null);
        setFolderId(id);
    }

    let content;
    if (state.status === 'loading') {
        content = <p className="text-sm text-gray-500">Đang tải…</p>;
    } else if (state.status === 'error') {
        content = (
            <p role="alert" className="text-sm text-red-600">
                {state.message}
            </p>
        );
    } else if (state.access.type === 'file') {
        content = (
            <SharedFilePreview token={token} file={state.access.file} canDownload={state.access.link.can_download} />
        );
    } else if (selected) {
        content = (
            <SharedFilePreview
                token={token}
                file={selected}
                canDownload={state.access.link.can_download}
                onBack={() => setSelected(null)}
            />
        );
    } else {
        const { folder, folders, files } = state.access;
        const atRoot = rootId === null || folder.id === rootId;
        content = (
            <div className="flex flex-col gap-3">
                <div className="flex items-center gap-2">
                    {!atRoot && folder.folder_id !== null && (
                        <button
                            type="button"
                            className="rounded border border-gray-300 px-3 py-1.5 text-sm"
                            onClick={() => openFolder(folder.folder_id as number)}
                        >
                            ← Thư mục cha
                        </button>
                    )}
                    <h2 className="truncate text-base font-semibold text-gray-900">{folder.name}</h2>
                </div>
                {folders.length === 0 && files.length === 0 ? (
                    <p className="text-sm text-gray-500">Thư mục trống.</p>
                ) : (
                    <ul className="divide-y divide-gray-200 rounded border border-gray-200 bg-white">
                        {folders.map((child) => (
                            <li key={`folder-${child.id}`}>
                                <button
                                    type="button"
                                    className="flex w-full items-center gap-2 px-3 py-2 text-left text-sm hover:bg-gray-50"
                                    onClick={() => openFolder(child.id)}
                                >
                                    <span aria-hidden>📁</span>
                                    <span className="truncate">{child.name}</span>
                                </button>
                            </li>
                        ))}
                        {files.map((file) => (
                            <li key={`file-${file.id}`}>
                                <button
                                    type="button"
                                    className="flex w-full items-center gap-2 px-3 py-2 text-left text-sm hover:bg-gray-50"
                                    onClick={() => setSelected(file)}
                                >
                                    <span aria-hidden>📄</span>
                                    <span className="min-w-0 flex-1 truncate">{file.name}</span>
                                    <span className="text-xs text-gray-500">{convertBytes(file.size)}</span>
                                </button>
                            </li>
                        ))}
                    </ul>
                )}
            </div>
        );
    }

    return (
        <main className="mx-auto max-w-5xl p-4">
            <Head title="Tệp được chia sẻ" />
            <h1 className="mb-4 text-lg font-semibold text-gray-900">Tệp được chia sẻ với bạn</h1>
            {content}
        </main>
    );
}
