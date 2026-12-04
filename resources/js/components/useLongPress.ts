import { useCallback, useEffect, useRef } from 'react';

/** Hold time in milliseconds before a press counts as a long press (Requirement 19.2). */
export const LONG_PRESS_MS = 500;

/**
 * Pointer handlers that call `onLongPress` after a held press. `consume()` returns true once after a
 * long press fired, so the click or context menu that follows the release can be ignored.
 * Passing no callback disables the handlers.
 */
export function useLongPress(onLongPress?: () => void) {
    const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
    const fired = useRef(false);
    const callback = useRef(onLongPress);
    callback.current = onLongPress;

    const cancel = useCallback(() => {
        if (timer.current !== null) clearTimeout(timer.current);
        timer.current = null;
    }, []);
    useEffect(() => cancel, [cancel]);

    const start = useCallback(() => {
        cancel();
        fired.current = false;
        timer.current = setTimeout(() => {
            timer.current = null;
            fired.current = true;
            callback.current?.();
        }, LONG_PRESS_MS);
    }, [cancel]);

    const consume = useCallback(() => {
        const was = fired.current;
        fired.current = false;
        return was;
    }, []);

    const handlers = onLongPress
        ? { onPointerDown: start, onPointerUp: cancel, onPointerLeave: cancel, onPointerCancel: cancel }
        : {};
    return { handlers, consume };
}
