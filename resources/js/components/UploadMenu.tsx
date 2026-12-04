import { useRef, useState } from 'react';
import { fromFileList, type UploadCandidate } from '../lib/browser/uploadFlow';

interface UploadMenuProps {
    onFiles: (candidates: UploadCandidate[]) => void;
    /** Optional extra entry for pages that also add links. */
    onAddLink?: () => void;
}

const item = 'block w-full px-4 py-2 text-left text-sm hover:bg-gray-100';

/** Upload button with "Upload files" and "Upload folder" (Requirements 11.8, 11.11). */
export default function UploadMenu({ onFiles, onAddLink }: UploadMenuProps) {
    const [open, setOpen] = useState(false);
    const filesRef = useRef<HTMLInputElement>(null);
    const folderRef = useRef<HTMLInputElement>(null);

    function picked(input: HTMLInputElement) {
        const list = input.files;
        if (list && list.length > 0) onFiles(fromFileList(list));
        input.value = '';
    }

    return (
        <div className="relative">
            <button
                type="button"
                aria-haspopup="menu"
                aria-expanded={open}
                className="rounded border border-gray-300 bg-white px-3 py-1.5 text-sm hover:bg-gray-50"
                onClick={() => setOpen((v) => !v)}
            >
                Upload
            </button>
            {open && (
                <div
                    role="menu"
                    className="absolute left-0 z-40 mt-1 w-44 rounded border border-gray-200 bg-white py-1 shadow-lg"
                >
                    <button
                        type="button"
                        role="menuitem"
                        className={item}
                        onClick={() => {
                            setOpen(false);
                            filesRef.current?.click();
                        }}
                    >
                        Upload files
                    </button>
                    <button
                        type="button"
                        role="menuitem"
                        className={item}
                        onClick={() => {
                            setOpen(false);
                            folderRef.current?.click();
                        }}
                    >
                        Upload folder
                    </button>
                    {onAddLink && (
                        <button
                            type="button"
                            role="menuitem"
                            className={item}
                            onClick={() => {
                                setOpen(false);
                                onAddLink();
                            }}
                        >
                            Add link
                        </button>
                    )}
                </div>
            )}
            <input
                ref={filesRef}
                type="file"
                multiple
                hidden
                aria-label="Select files"
                data-testid="upload-files-input"
                onChange={(e) => picked(e.currentTarget)}
            />
            <input
                ref={folderRef}
                type="file"
                hidden
                aria-label="Select folder"
                data-testid="upload-folder-input"
                {...{ webkitdirectory: '', directory: '' }}
                onChange={(e) => picked(e.currentTarget)}
            />
        </div>
    );
}
