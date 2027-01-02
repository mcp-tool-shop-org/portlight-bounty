// @ts-check
import { defineConfig } from 'astro/config';
import starlight from '@astrojs/starlight';
import tailwindcss from '@tailwindcss/vite';

// https://astro.build/config
export default defineConfig({
  site: 'https://mcp-tool-shop-org.github.io',
  base: '/portlight-bounty',
  integrations: [
    starlight({
      title: 'Portlight Bounty',
      description:
        'A trade game. The Rust simulation is the rules. The Godot chart is what you play.',
      logo: {
        src: './src/assets/logo.png',
        alt: '',
        href: '/portlight-bounty/',
        replacesTitle: false,
      },
      disable404Route: true,
      social: [
        { icon: 'github', label: 'GitHub', href: 'https://github.com/mcp-tool-shop-org/portlight-bounty' },
      ],
      sidebar: [
        {
          label: 'Handbook',
          items: [{ autogenerate: { directory: 'handbook' } }],
        },
      ],
      customCss: ['./src/styles/starlight-custom.css'],
      head: [
        {
          tag: 'script',
          content:
            "document.addEventListener('DOMContentLoaded',()=>{document.querySelectorAll('.sl-markdown-content pre, .sl-markdown-content table').forEach((el)=>{if(!el.hasAttribute('tabindex'))el.setAttribute('tabindex','0');});});",
        },
      ],
    }),
  ],
  vite: {
    plugins: [tailwindcss()],
  },
});
