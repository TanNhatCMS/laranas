import { useEffect, useState } from 'react';

export const THEME_KEY = 'laranas.theme';

function applyTheme(dark: boolean): void {
    if (typeof document === 'undefined') return;
    if (dark) {
        document.documentElement.dataset.theme = 'dark';
    } else {
        delete document.documentElement.dataset.theme;
    }
}

function readStoredTheme(): boolean {
    if (typeof window === 'undefined') return false;
    try {
        return window.localStorage.getItem(THEME_KEY) === 'dark';
    } catch {
        return false;
    }
}

export function useTheme(): [boolean, () => void] {
    const [dark, setDark] = useState(false);

    useEffect(() => {
        const stored = readStoredTheme();
        applyTheme(stored);
        if (stored) {
            setDark(true);
        }

        function handleStorage(event: StorageEvent): void {
            if (event.key !== THEME_KEY && event.key !== null) return;
            const next = readStoredTheme();
            applyTheme(next);
            setDark(next);
        }

        window.addEventListener('storage', handleStorage);
        return () => {
            window.removeEventListener('storage', handleStorage);
        };
    }, []);

    function toggleTheme(): void {
        const next = !dark;
        try {
            window.localStorage.setItem(THEME_KEY, next ? 'dark' : 'light');
        } catch {
            // Private mode: the choice lasts for this page only.
        }
        applyTheme(next);
        setDark(next);
    }

    return [dark, toggleTheme];
}
