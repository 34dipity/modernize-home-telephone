import { type APIRequestContext, expect, type Page } from "@playwright/test";
import { z } from "zod";
import {
	type Call,
	callSchema,
	type Settings,
	settingsSchema,
} from "../../src/contracts";

export const origin = "http://localhost:8787";
const HTTP_OK = 200;
const HTTP_ACCEPTED = 202;
const RECORDING_COMPLETION_MS = 10000;
const CALL_ARRIVAL_MS = 15000;
export interface Caller {
	number: string;
	patienceMs: number;
	talkMs: number;
}
const CALLER: Caller = {
	number: "0312345678",
	patienceMs: 30000,
	talkMs: 60000,
};
export async function calls(request: APIRequestContext): Promise<Call[]> {
	const response = await request.get("/api/calls");
	expect(response.status()).toBe(HTTP_OK);
	return z.array(callSchema).parse(await response.json());
}
export async function incoming(
	request: APIRequestContext,
	caller: Partial<Caller> = {},
): Promise<string> {
	const line = process.env["HOMEPHONE_LAB_LINE"];
	if (!line) throw new Error("The lab has no telephone line");
	const { number, patienceMs, talkMs } = { ...CALLER, ...caller };
	const previous = new Set((await calls(request)).map((call) => call.id));
	const response = await request.post(
		`${line}/calls/${number}/${patienceMs}/${talkMs}`,
	);
	expect(response.status()).toBe(HTTP_ACCEPTED);
	let id: string | undefined;
	await expect
		.poll(
			async (): Promise<string | undefined> => {
				id = (await calls(request)).find((call) => !previous.has(call.id))?.id;
				return id;
			},
			{ timeout: CALL_ARRIVAL_MS },
		)
		.toBeDefined();
	if (!id) throw new Error("The gateway did not admit the new call");
	return id;
}
export async function command(
	request: APIRequestContext,
	id: string,
	action: string,
): Promise<void> {
	const response = await request.post(`/api/calls/${id}/commands`, {
		headers: { Origin: origin },
		data: { action },
	});
	expect(response.status()).toBe(HTTP_OK);
}
export async function settings(request: APIRequestContext): Promise<Settings> {
	const response = await request.get("/api/settings");
	expect(response.status()).toBe(HTTP_OK);
	return settingsSchema.parse(await response.json());
}
export async function saveSettings(
	request: APIRequestContext,
	value: Settings,
): Promise<void> {
	const response = await request.put("/api/settings", {
		headers: { Origin: origin },
		data: value,
	});
	expect(response.status()).toBe(HTTP_OK);
}
export async function completed(
	request: APIRequestContext,
	id: string,
): Promise<void> {
	await expect
		.poll(
			async (): Promise<boolean> =>
				(await calls(request)).some(
					(call) =>
						call.id === id &&
						call.phase === "ended" &&
						call.processing === "complete" &&
						call.recording.status === "available",
				),
			{ timeout: RECORDING_COMPLETION_MS },
		)
		.toBe(true);
}

/** Registers the browser, because the gateway ends a call that no phone can receive. */
export async function answerable(page: Page): Promise<void> {
	await page.goto("/");
	await page
		.getByRole("button", { name: "ブラウザー通話を有効にする", exact: true })
		.click();
	await expect(
		page.getByText("ブラウザーで応答できます。", { exact: true }),
	).toBeVisible();
}

export async function recordedCall(
	page: Page,
	request: APIRequestContext,
): Promise<string> {
	await answerable(page);
	const id = await incoming(request);
	await page.getByRole("button", { name: "応答する", exact: true }).click();
	await expect(page.locator(".active-call")).toContainText("通話中");
	await expect
		.poll(
			async (): Promise<number> =>
				page
					.getByLabel("通話音声", { exact: true })
					.evaluate((audio): number =>
						audio instanceof HTMLAudioElement ? audio.currentTime : 0,
					),
		)
		.toBeGreaterThan(1);
	await command(request, id, "hangup");
	await completed(request, id);
	await page
		.getByRole("button", { name: "ブラウザー通話を無効にする", exact: true })
		.click();
	return id;
}
