import { Head } from '@inertiajs/react';
import { useMemo, useRef, useState, type ChangeEvent, type DragEvent } from 'react';
import TransferProvider from '../components/TransferProvider';
import TransferWidget from '../components/TransferWidget';
import { createFileRequestTransport, EXPIRED_MESSAGE, QUOTA_MESSAGE } from '../lib/browser/fileRequestTransport';
import { createUploadQueue } from '../lib/browser/uploadQueue';

export interface FileRequestProps {
    token: string;
    valid: boolean;
    expired: boolean;
    folder_name: string;
}

/**
 * Public upload-only page (Requirements 14.4, 14.5, 14.7, 14.10). It shows the target folder
 * name and a drop zone, never the folder's content. Transfers run in a queue of their own so
 * they use the file-request endpoint instead of the signed-in chunk API.
 */
export default function FileRequest({ token, valid, expired, folder_name }: FileRequestProps) {
    const [rejection, setRejection] = useState<number | null>(null);
    const [dragging, setDragging] = useState(false);
    const input = useRef<HTMLInputElement>(null);

    const queue = useMemo(
        () => createUploadQueue({ transport: createFileRequestTransport(token, { onRejected: setRejection }) }),
        [token],
    );

    function addFiles(list: FileList | null) {
        if (!list || list.length === 0) return;
        setRejection(null);
        for (const file of Array.from(list)) {
            queue.enqueue({ fileName: file.name, size: file.size, folderId: null, file, folderName: folder_name });
        }
    }

    function onDrop(event: DragEvent<HTMLDivElement>) {
        event.preventDefault();
        setDragging(false);
        addFiles(event.dataTransfer.files);
    }

    function onPick(event: ChangeEvent<HTMLInputElement>) {
        addFiles(event.target.files);
        event.target.value = '';
    }

    if (!valid) {
        return (
            <main className="mx-auto mt-24 max-w-md rounded-lg border border-gray-200 bg-white p-6 text-center shadow-sm">
                <Head title="File request" />
                <h1 className="text-xl font-semibold text-gray-900">Link not available</h1>
                <p role="alert" className="mt-2 text-sm text-red-600">
                    This file request link is not valid.
                </p>
            </main>
        );
    }

    const blocked = expired || rejection === 410;
    const banner = blocked ? EXPIRED_MESSAGE : rejection === 413 ? QUOTA_MESSAGE : null;

    return (
        <TransferProvider queue={queue}>
            <main className="mx-auto mt-16 max-w-xl p-4">
                <Head title="File request" />
                <h1 className="text-xl font-semibold text-gray-900">Upload files to “{folder_name}”</h1>
                <p className="mt-1 text-sm text-gray-600">
                    Files you upload are sent to this folder. You cannot see what it already contains.
                </p>
                {banner ? (
                    <p role="alert" className="mt-4 rounded border border-red-200 bg-red-50 p-3 text-sm text-red-700">
                        {banner}
                    </p>
                ) : null}
                {blocked ? null : (
                    <div
                        data-testid="drop-zone"
                        onDragOver={(e) => {
                            e.preventDefault();
                            setDragging(true);
                        }}
                        onDragLeave={() => setDragging(false)}
                        onDrop={onDrop}
                        className={`mt-4 flex min-h-44 flex-col items-center justify-center gap-3 rounded-lg border-2 border-dashed p-6 text-center ${
                            dragging ? 'border-blue-600 bg-blue-50' : 'border-gray-300 bg-white'
                        }`}
                    >
                        <p className="text-sm text-gray-700">Drop files here</p>
                        <button
                            type="button"
                            className="min-h-11 rounded-md bg-blue-600 px-4 py-2 text-sm font-medium text-white hover:bg-blue-700"
                            onClick={() => input.current?.click()}
                        >
                            Choose files
                        </button>
                        <input
                            ref={input}
                            type="file"
                            multiple
                            aria-label="Choose files"
                            data-testid="file-input"
                            className="hidden"
                            onChange={onPick}
                        />
                    </div>
                )}
            </main>
            <TransferWidget />
        </TransferProvider>
    );
}
