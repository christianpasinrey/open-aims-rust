<script setup lang="ts">
import { Head, useForm } from '@inertiajs/vue3';
import type { VNode } from 'vue';
import AuthLayout from '@/layouts/AuthLayout.vue';

// Not under `auth/`, so the default layout would be the app shell; render the auth card instead.
defineOptions({
    layout: (h: (type: unknown, props: unknown, children: unknown) => VNode, page: VNode) =>
        h(
            AuthLayout,
            {
                title: 'Authorize application',
                description: 'An application is asking to use AIMS on your behalf.',
            },
            () => page,
        ),
});

const props = defineProps<{
    client: { id: string; name: string };
    redirect_origin: string;
    redirect_uri: string;
    scope: string;
    auth_token: string;
}>();

const form = useForm({ decision: '', auth_token: props.auth_token });

function decide(decision: 'approve' | 'deny') {
    form.decision = decision;
    form.post('/oauth/authorize');
}
</script>

<template>
    <Head title="Authorize application" />

    <div class="flex flex-col gap-4">
        <div
            class="rounded-md border border-border bg-card px-4 py-3 text-[13px] text-foreground"
        >
            <p class="text-[15px] font-semibold" data-test="client-name">
                {{ client.name }}
            </p>
            <dl class="mt-3 flex flex-col gap-2">
                <div>
                    <dt class="text-[12px] text-muted-foreground">
                        Will send you back to
                    </dt>
                    <!-- Scheme and host in full, never truncated: this is what the user must recognise. -->
                    <dd
                        class="font-mono text-[14px] font-semibold break-all"
                        data-test="redirect-origin"
                    >
                        {{ redirect_origin }}
                    </dd>
                    <dd
                        class="truncate font-mono text-[12px] text-muted-foreground"
                        :title="redirect_uri"
                        data-test="redirect-uri"
                    >
                        {{ redirect_uri }}
                    </dd>
                </div>
                <div>
                    <dt class="text-[12px] text-muted-foreground">
                        Permission
                    </dt>
                    <dd data-test="scope">
                        <span class="font-mono text-[12px]">{{ scope }}</span>
                        · use AIMS through the Model Context Protocol, as you
                    </dd>
                </div>
            </dl>
        </div>

        <p class="text-[12px] text-muted-foreground">
            Only approve applications you started yourself. You can revoke
            access later.
        </p>

        <div class="flex gap-3">
            <button
                type="button"
                :disabled="form.processing"
                data-test="deny-button"
                class="inline-flex h-10 flex-1 items-center justify-center rounded-md border border-border bg-card text-[13px] font-medium text-foreground transition-colors hover:bg-accent disabled:cursor-not-allowed disabled:opacity-60"
                @click="decide('deny')"
            >
                Deny
            </button>
            <button
                type="button"
                :disabled="form.processing"
                data-test="approve-button"
                class="inline-flex h-10 flex-1 items-center justify-center rounded-md bg-brand text-[13px] font-medium text-brand-foreground transition-opacity hover:opacity-90 disabled:cursor-not-allowed disabled:opacity-60"
                @click="decide('approve')"
            >
                Approve
            </button>
        </div>
    </div>
</template>
