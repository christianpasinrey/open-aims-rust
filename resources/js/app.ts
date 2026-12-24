import { createInertiaApp } from '@inertiajs/vue3';
import { initializeTheme } from '@/composables/useAppearance';
import AppLayout from '@/layouts/AppLayout.vue';
import AuthLayout from '@/layouts/AuthLayout.vue';
import PortalLayout from '@/layouts/PortalLayout.vue';
import SettingsLayout from '@/layouts/settings/Layout.vue';
import { initializeCronitorRum } from '@/lib/cronitorRum';
import { initializeFlashToast } from '@/lib/flashToast';

const appName = import.meta.env.VITE_APP_NAME || 'AIMS';

createInertiaApp({
    title: (title) => (title ? `${title} - ${appName}` : appName),
    layout: (name) => {
        switch (true) {
            case name === 'Welcome':
                return null;
            case name.startsWith('auth/'):
            case name === 'portal/AcceptInvitation':
            // Onboarding passes title/description layout props, which only
            // AuthLayout renders; inside AppLayout the form ran edge to edge.
            case name === 'workspace/Onboarding':
                return AuthLayout;
            case name.startsWith('settings/'):
                return [AppLayout, SettingsLayout];
            case name.startsWith('portal/'):
                return PortalLayout;
            default:
                return AppLayout;
        }
    },
    progress: {
        color: '#4B5563',
    },
});

// This will set light / dark mode on page load...
initializeTheme();

// This will listen for flash toast data from the server...
initializeFlashToast();

// This will start Cronitor RUM tracking if a client key is configured...
initializeCronitorRum();
