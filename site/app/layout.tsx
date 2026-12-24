import type { Metadata, Viewport } from 'next'
import { headers } from 'next/headers'
import './globals.css'
import { lookFontVariables } from './fonts'
import JsonLd from '@/components/JsonLd'
import { DESCRIPTION, LINKS, LONG_DESCRIPTION, SITE_URL } from '@/lib/site'
import { HOME_TITLE, OG_IMAGE, ORGANIZATION_NAME, SITE_NAME, TWITTER_HANDLE, siteGraph } from '@/lib/seo'
import { LANGUAGE_CODES, LANGUAGE_STORAGE_KEY, RIGHT_TO_LEFT } from '@/lib/i18n'
import { currentLanguage } from '@/lib/language'

// Every page is rendered per request so middleware can give its scripts a
// fresh CSP nonce; a prerendered page would carry no nonce and could only run
// under 'unsafe-inline'.
export const dynamic = 'force-dynamic'

export const metadata: Metadata = {
  metadataBase: new URL(SITE_URL),
  title: {
    default: HOME_TITLE,
    template: '%s · noah',
  },
  description: DESCRIPTION,
  applicationName: SITE_NAME,
  keywords: [
    'free ai code editor',
    'ai code editor',
    'ai ide',
    'ai coding agent',
    'bring your own key',
    'byok ai editor',
    'deepseek code editor',
    'qwen code editor',
    'local llm code editor',
    'ollama code editor',
    'cursor alternative',
    'zed fork',
    'private ai ide',
    'shepherd agent',
    'house of asher',
  ],
  authors: [{ name: ORGANIZATION_NAME, url: LINKS.asherin }],
  creator: ORGANIZATION_NAME,
  publisher: ORGANIZATION_NAME,
  category: 'technology',
  alternates: { canonical: '/' },
  openGraph: {
    type: 'website',
    locale: 'en_US',
    url: '/',
    siteName: SITE_NAME,
    title: HOME_TITLE,
    description: LONG_DESCRIPTION,
    images: [OG_IMAGE],
  },
  twitter: {
    card: 'summary_large_image',
    site: TWITTER_HANDLE,
    creator: TWITTER_HANDLE,
    title: HOME_TITLE,
    description: DESCRIPTION,
    images: [{ url: OG_IMAGE.url, alt: OG_IMAGE.alt }],
  },
  robots: {
    index: true,
    follow: true,
    googleBot: { index: true, follow: true, 'max-image-preview': 'large', 'max-snippet': -1 },
  },
  formatDetection: { telephone: false, email: false, address: false },
  icons: {
    icon: [
      { url: '/favicon.ico?v=lily', sizes: 'any' },
      { url: '/icon-192.png?v=lily', sizes: '192x192', type: 'image/png' },
      { url: '/icon.png?v=lily', sizes: '512x512', type: 'image/png' },
    ],
    apple: '/apple-touch-icon.png?v=lily',
  },
}

export const viewport: Viewport = {
  width: 'device-width',
  initialScale: 1,
  themeColor: '#0f1114',
  colorScheme: 'dark',
}

// A visitor on an English url who has chosen another language, or whose
// browser speaks one the site speaks, is taken to that language before the
// page paints. A remembered "en" is a choice too and stays. Crawlers run no
// script and keep the url they asked for.
const LANGUAGE_SCRIPT = `(function(){var L=${JSON.stringify(LANGUAGE_CODES)};var p=location.pathname;if(L.indexOf(p.split('/')[1])>-1)return;var s=null;try{s=localStorage.getItem(${JSON.stringify(LANGUAGE_STORAGE_KEY)})}catch(e){}var w=s||(navigator.language||'').split('-')[0].toLowerCase();if(w&&w!=='en'&&L.indexOf(w)>-1){location.replace('/'+w+(p==='/'?'':p)+location.search+location.hash)}})()`

export default async function RootLayout({ children }: { children: React.ReactNode }) {
  const nonce = (await headers()).get('x-nonce') ?? undefined
  const language = await currentLanguage()
  return (
    <html
      lang={language}
      dir={RIGHT_TO_LEFT.includes(language) ? 'rtl' : 'ltr'}
      className={lookFontVariables}
      suppressHydrationWarning
    >
      <head>
        <script nonce={nonce} dangerouslySetInnerHTML={{ __html: LANGUAGE_SCRIPT }} />
        <link rel="preload" as="image" href="/wallpaper.jpg" fetchPriority="high" />
        <JsonLd data={siteGraph()} />
      </head>
      <body>{children}</body>
    </html>
  )
}
