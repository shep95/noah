import type { Metadata } from 'next'
import Download from '@/components/landing/Download'
import Shell from '@/components/landing/Shell'
import { HOME_TITLE, pageMetadata } from '@/lib/seo'
import { DEFAULT_LANGUAGE, dictionary } from '@/lib/i18n'
import { HOME_COPY } from '@/lib/home-copy'
import { currentLanguage } from '@/lib/language'
import { availableInstallers } from '@/lib/installers'

export async function generateMetadata(): Promise<Metadata> {
  const language = await currentLanguage()
  return pageMetadata({
    path: '/',
    title: HOME_TITLE,
    description: dictionary(language).home.description,
    absoluteTitle: true,
    language,
    translated: true,
  })
}

// Positions in the english "inside" list; anything not named here lands in
// the first group, so a new item is never dropped from the page.
const GROUPS = [
  [0, 4, 5, 6, 7, 8, 10, 14, 15, 24, 26],
  [9, 11, 12, 23, 25, 28],
  [1, 2, 13, 18, 27, 34],
  [3, 16, 29, 30, 36, 37],
  [17, 31, 32, 33],
]

export default async function Home() {
  const language = await currentLanguage()
  const t = dictionary(language)
  const copy = HOME_COPY[language]
  const [readsFirst, yourModels] = t.features
  const installers = availableInstallers()
  const inside = t.inside ?? dictionary(DEFAULT_LANGUAGE).inside
  const against = t.against ?? dictionary(DEFAULT_LANGUAGE).against
  const warning = t.warning ?? dictionary(DEFAULT_LANGUAGE).warning

  const grouped = new Set(GROUPS.flat())
  const items = inside?.items ?? []
  const groups = [
    { name: copy.g1, items: items.filter((_, index) => !grouped.has(index)) },
    ...[copy.g2, copy.g3, copy.g4, copy.g5, copy.g6].map((name, group) => ({
      name,
      items: items.filter((_, index) => GROUPS[group]?.includes(index)),
    })),
  ]

  const rows = [
    { title: readsFirst.title, body: readsFirst.body, image: '/screens/room.jpg', alt: 'shepherd beside the settings panel' },
    { title: yourModels.title, body: yourModels.body, image: '/screens/models.jpg', alt: 'model provider settings' },
    { title: copy.studioTitle, body: copy.studioBody, image: '/screens/studio.jpg', alt: 'studio chat over a water lily wallpaper' },
  ]

  const download = <Download language={language} t={t.download} installers={installers} />
  const warned = warning && (
    <details className="h-warn">
      <summary>{copy.warn}</summary>
      <div>
        <p>{warning.lede}</p>
        {warning.layers.map((layer) => (
          <section key={layer.who}>
            <h3>{layer.who}</h3>
            <p>{layer.what}</p>
          </section>
        ))}
        <p>{warning.root}</p>
        <p>{warning.note}</p>
      </div>
    </details>
  )

  return (
    <Shell>
      <main className="h-home">
        <header className="h-hero">
          <div className="h-wrap">
            <div className="h-col">
              <h1 aria-label="noah" dir="ltr">
                {Array.from('noah').map((letter, index) => (
                  <span key={index} aria-hidden>{letter}</span>
                ))}
              </h1>
              <p className="h-line">{copy.line}</p>
              <p>{t.hero.proof}</p>
              {download}
              {warned}
            </div>
          </div>
        </header>

        <div className="h-wrap">
          <figure className="h-stage">
            <div className="h-shot">
              <img
                src="/screens/home.jpg"
                alt="noah with shepherd and settings open over a water lily wallpaper"
                width={1400}
                height={865}
                fetchPriority="high"
              />
              {[copy.m1, copy.m2, copy.m3, copy.m4, copy.m5].map((label, index) => (
                <button key={index} type="button" className="h-dot" aria-label={label}>
                  <span>{label}</span>
                </button>
              ))}
              <i className="h-sweep" aria-hidden />
            </div>
          </figure>
        </div>

        <section className="h-section" id="features">
          <div className="h-wrap">
            <h2 className="l-reveal">{copy.built}</h2>
            {rows.map((row, index) => (
              <div key={row.image} className="h-row l-reveal">
                <div>
                  <p className="h-num">0{index + 1}</p>
                  <h3>{row.title.replace('\n', ' ')}</h3>
                  <p>{row.body}</p>
                </div>
                <figure>
                  <img src={row.image} alt={row.alt} width={1200} height={771} loading="lazy" decoding="async" />
                </figure>
              </div>
            ))}
          </div>
        </section>

        <section className="h-section" id="privacy">
          <div className="h-wrap">
            <h2 className="l-reveal">{t.privacy.title}</h2>
            <p>{t.privacy.body}</p>
            <div className="h-three l-reveal">
              <div><h3>{copy.h1}</h3><p>{copy.p1}</p></div>
              <div><h3>{copy.h2}</h3><p>{copy.p2}</p></div>
              <div><h3>{copy.h3}</h3><p>{copy.p3}</p></div>
            </div>
          </div>
        </section>

        {inside && (
          <section className="h-section" id="inside">
            <div className="h-wrap">
              <h2 className="l-reveal">{copy.inside}</h2>
              <p>{inside.lede}</p>
              <div className="h-more l-reveal">
                {groups.map((group) => (
                  <details key={group.name}>
                    <summary>{group.name}</summary>
                    <ul>
                      {group.items.map((item) => (
                        <li key={item}>{item}</li>
                      ))}
                    </ul>
                  </details>
                ))}
              </div>
            </div>
          </section>
        )}

        {against && (
          <section className="h-section" id="against">
            <div className="h-wrap">
              <h2 className="l-reveal">{copy.questions}</h2>
              <div className="h-more l-reveal">
                <details>
                  <summary>{copy.why}</summary>
                  <ul>
                    {against.items.map((item) => (
                      <li key={item}>{item}</li>
                    ))}
                  </ul>
                  <p>{against.note}</p>
                </details>
              </div>
            </div>
          </section>
        )}

        <section className="h-end" id="download">
          <h2 className="l-reveal">{t.cta.lineOne}<br />{t.cta.lineTwo}</h2>
          {download}
          {warned}
        </section>
      </main>
    </Shell>
  )
}
