import { useEffect, useRef, useState } from 'react';
import { validateRename } from '../lib/browser/rename';

interface InlineRenameProps {
    initialName: string;
    /** Names of the other items in the open folder (excludes the item being renamed). */
    siblingNames: readonly string[];
    onCommit: (name: string) => void;
    onCancel: () => void;
}

const ERRORS = { empty: 'Name cannot be empty.', duplicate: 'An item with this name already exists.' } as const;

/** In-place name editor: Enter saves, Escape cancels, leaving the field saves a valid name or cancels (Requirement 18.12). */
export default function InlineRename({ initialName, siblingNames, onCommit, onCancel }: InlineRenameProps) {
    const [value, setValue] = useState(initialName);
    const [error, setError] = useState<string | null>(null);
    const inputRef = useRef<HTMLInputElement>(null);
    const finished = useRef(false);

    useEffect(() => {
        inputRef.current?.focus();
        inputRef.current?.select();
    }, []);

    const finish = (commit: boolean, fromBlur = false) => {
        if (finished.current) return;
        if (!commit) {
            finished.current = true;
            onCancel();
            return;
        }
        const result = validateRename(value, siblingNames);
        if (!result.ok) {
            if (fromBlur) {
                finished.current = true;
                onCancel();
            } else setError(ERRORS[result.error]);
            return;
        }
        finished.current = true;
        if (result.name === initialName) onCancel();
        else onCommit(result.name);
    };

    return (
        <span className="flex min-w-0 flex-1 flex-col" onClick={(e) => e.stopPropagation()}>
            <input
                ref={inputRef}
                value={value}
                aria-label="Name"
                aria-invalid={error !== null}
                className="min-w-0 rounded border border-blue-400 px-1 py-0.5 text-sm"
                onChange={(e) => {
                    setValue(e.target.value);
                    setError(null);
                }}
                onKeyDown={(e) => {
                    if (e.key === 'Enter') {
                        e.preventDefault();
                        finish(true);
                    } else if (e.key === 'Escape') {
                        e.preventDefault();
                        e.stopPropagation();
                        finish(false);
                    }
                }}
                onBlur={() => finish(true, true)}
            />
            {error && (
                <span role="alert" className="text-xs text-red-600">
                    {error}
                </span>
            )}
        </span>
    );
}
