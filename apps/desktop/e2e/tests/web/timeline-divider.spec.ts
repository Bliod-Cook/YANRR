import type { Page } from "@playwright/test"
import { expect, test } from "@playwright/test"
import sharp from "sharp"

test.use({ viewport: { width: 1280, height: 720 }, deviceScaleFactor: 1 })

async function expectDividerAtWindowTop(page: Page, x: number, width: 1 | 2) {
  const screenshot = await page.screenshot({
    animations: "disabled",
    clip: { x: x - 1, y: 0, width: 3, height: 31 },
  })
  const { data, info } = await sharp(screenshot).raw().toBuffer({ resolveWithObject: true })
  const pixel = (column: number, y: number) => {
    const offset = (y * info.width + column) * info.channels
    return [...data.subarray(offset, offset + info.channels)]
  }
  const color = pixel(1, 30)
  expect(color).not.toEqual(pixel(0, 30))
  for (const y of [0, 10, 19, 30]) {
    for (let column = 1; column <= width; column++) {
      expect(pixel(column, y), `divider pixel at (${x + column - 1}, ${y})`).toEqual(color)
    }
    if (width === 1) expect(pixel(2, y)).not.toEqual(color)
  }
  return color
}

for (const view of ["articles", "audios", "notifications"]) {
  test(`the ${view} divider reaches the window top at rest, on hover and during a drag`, async ({
    page,
  }) => {
    await page.route("**/api/**", (route) => route.abort())
    await page.goto(`/timeline/${view}/all/pending`)
    await page.evaluate(() => document.body.style.setProperty("--fo-window-padding-top", "30px"))

    const splitter = page.locator("main").getByRole("separator")
    await expect(splitter).toBeVisible({ timeout: 60_000 })
    const bounds = (await splitter.boundingBox())!
    expect(bounds.y).toBe(20)
    const x = Math.round(bounds.x)
    await expectDividerAtWindowTop(page, x, 1)

    await page.mouse.move(x + 1, 100)
    const hoverColor = await expectDividerAtWindowTop(page, x, 2)
    await page.mouse.down()
    await page.mouse.move(x + 31, 100, { steps: 3 })
    const draggedX = Math.round((await splitter.boundingBox())!.x)
    expect(draggedX).toBe(x + 30)
    expect(await expectDividerAtWindowTop(page, draggedX, 2)).not.toEqual(hoverColor)
    await page.mouse.up()
    await page.mouse.move(0, 100)
    await expectDividerAtWindowTop(page, draggedX, 1)
  })
}
