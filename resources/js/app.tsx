import '../css/app.css';
import '../css/soft-ui.css';
import '../css/admin.css';
import { createInertiaApp, router } from '@inertiajs/react';
import PersistentLayout from './components/PersistentLayout';

void createInertiaApp({
    layout: () => PersistentLayout,
    serverHead: true,
    progress: {
        color: '#F53003',
    },
});

if (import.meta.env.DEV && typeof document !== 'undefined') {
    document.addEventListener('laravel:restarted', (event) => {
        event.preventDefault();
        router.reload();
    });
}
