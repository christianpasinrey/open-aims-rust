import stylistic from '@stylistic/eslint-plugin';
import { defineConfigWithVueTs, vueTsConfigs } from '@vue/eslint-config-typescript';
import prettier from 'eslint-config-prettier/flat';
import importPlugin from 'eslint-plugin-import';
import vue from 'eslint-plugin-vue';

const controlStatements = [
    'if',
    'return',
    'for',
    'while',
    'do',
    'switch',
    'try',
    'throw',
];
const paddingAroundControl = [
    ...controlStatements.flatMap((stmt) => [
        { blankLine: 'always', prev: '*', next: stmt },
        { blankLine: 'always', prev: stmt, next: '*' },
    ]),
];

export default defineConfigWithVueTs(
    vue.configs['flat/essential'],
    vueTsConfigs.recommended,
    {
        plugins: {
            import: importPlugin,
        },
        settings: {
            'import/resolver': {
                typescript: {
                    alwaysTryTypes: true,
                    project: './tsconfig.json',
                },
                node: true,
            },
        },
        rules: {
            'vue/multi-word-component-names': 'off',
            '@typescript-eslint/no-explicit-any': 'off',
            '@typescript-eslint/consistent-type-imports': [
                'error',
                {
                    prefer: 'type-imports',
                    fixStyle: 'separate-type-imports',
                },
            ],
            'import/order': [
                'error',
                {
                    groups: ['builtin', 'external', 'internal', 'parent', 'sibling', 'index'],
                    alphabetize: {
                        order: 'asc',
                        caseInsensitive: true,
                    },
                },
            ],
            'import/consistent-type-specifier-style': [
                'error',
                'prefer-top-level',
            ],
        },
    },
    {
        plugins: {
            '@stylistic': stylistic,
        },
        rules: {
            '@stylistic/brace-style': ['error', '1tbs', { allowSingleLine: false }],
            '@stylistic/padding-line-between-statements': [
                'error',
                ...paddingAroundControl,
            ],
        },
    },
    {
        ignores: [
            'vendor',
            'node_modules',
            'public',
            'bootstrap/ssr',
            'tailwind.config.js',
            'vite.config.ts',
            'resources/js/actions/**',
            'resources/js/components/ui/*',
            'resources/js/routes/**',
            'resources/js/wayfinder/**',
        ],
    },
    // Member-written HTML reaches the page only through lib/markdown.ts, which sanitizes it. A new
    // v-html, or marked/DOMPurify used anywhere else, has to be added to these lists on purpose.
    {
        rules: {
            'vue/no-v-html': 'error',
            'no-restricted-imports': [
                'error',
                {
                    paths: [
                        {
                            name: 'marked',
                            message:
                                'Render markdown with renderMarkdown()/renderMarkdownSegments() from @/lib/markdown: they sanitize.',
                        },
                        {
                            name: 'dompurify',
                            message: 'Sanitizing lives in @/lib/markdown.',
                        },
                    ],
                },
            ],
        },
    },
    {
        files: [
            'resources/js/lib/markdown.ts',
            'resources/js/lib/markdown.legacy-serializer.test.ts',
        ],
        rules: { 'no-restricted-imports': 'off' },
    },
    {
        // MarkdownContent and initiatives/Show render lib/markdown output; the modal renders the
        // server-generated QR code SVG.
        files: [
            'resources/js/components/repo/MarkdownContent.vue',
            'resources/js/pages/initiatives/Show.vue',
            'resources/js/components/TwoFactorSetupModal.vue',
        ],
        rules: { 'vue/no-v-html': 'off' },
    },
    prettier, // Turn off all rules that might conflict with Prettier
    {
        plugins: {
            '@stylistic': stylistic,
        },
        rules: {
            curly: ['error', 'all'],
            '@stylistic/brace-style': ['error', '1tbs', { allowSingleLine: false }],
        },
    },
);
