import { toast } from 'vue-sonner';

/**
 * Creating a personal token needs a recent password confirmation: the endpoint
 * answers 423 until then. Send the browser to confirm it and back to the page.
 */
export function confirmPasswordFirst(): void {
    toast.info('Confirma tu contraseña para crear el token.');
    window.setTimeout(
        () =>
            window.location.assign('/settings/developer/confirm-password'),
        1200,
    );
}
