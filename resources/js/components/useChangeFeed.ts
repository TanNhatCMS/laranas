import { useEffect, useRef } from 'react';
import { followChanges, touchesFolder } from '../lib/browser/changeFeed';

/**
 * Calls `onChange` when another tab, device or user changes something in `folderId`.
 * Long-polls only while the tab is visible; `null` turns it off.
 */
export function useChangeFeed(folderId: number | null, onChange: () => void): void {
    const latest = useRef(onChange);
    latest.current = onChange;

    useEffect(() => {
        if (folderId === null) return;
        let controller: AbortController | null = null;

        const start = () => {
            if (controller) return;
            const current = new AbortController();
            controller = current;
            void followChanges({
                signal: current.signal,
                onChanges: (changes) => {
                    if (changes.some((change) => touchesFolder(change, folderId))) latest.current();
                },
                onExpired: () => latest.current(),
            });
        };
        const stop = () => {
            controller?.abort();
            controller = null;
        };
        const onVisibility = () => {
            if (document.hidden) {
                stop();
            } else {
                // Catch up on whatever changed while the tab was hidden.
                latest.current();
                start();
            }
        };

        if (!document.hidden) start();
        document.addEventListener('visibilitychange', onVisibility);
        return () => {
            document.removeEventListener('visibilitychange', onVisibility);
            stop();
        };
    }, [folderId]);
}
