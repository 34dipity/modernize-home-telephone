import { render, screen } from "@testing-library/react";
import { expect, test } from "vitest";
import type { BrowserState } from "./browser-phone";
import { Calls } from "./Calls";
import type { Call, Status } from "./contracts";
import type { Workspace } from "./service";

const call: Call = {
	id: "20dd9efa-244c-47d3-8653-52bb05fab038",
	direction: "inbound",
	caller: "0775511234",
	phase: "connected",
	started_at: 1,
	ended_at: null,
	reason: null,
	transcript: [],
	summary: null,
	recording: { status: "none" },
	processing: "pending",
	last_error: null,
};
const status: Status = {
	instance_id: "20dd9efa-244c-47d3-8653-52bb05fab038",
	mode: "lab",
	gateway_ready: true,
	ai_configured: true,
	vapid_public_key: null,
	recording: {
		enabled: true,
		destination: "local",
		max_seconds: 7200,
		minimum_bytes: 460816384,
	},
};
const phone: BrowserState = {
	phase: "ready",
	muted: false,
	audioBlocked: false,
};
const show = (calls: Call[]): void => {
	const workspace: Workspace = {
		cursor: 0,
		calls,
		connected: true,
		error: null,
		status,
	};
	render(
		<Calls
			workspace={workspace}
			phone={phone}
			busy={false}
			perform={async (operation): Promise<void> => {
				await operation();
			}}
		/>,
	);
};

test("a connected call offers keypad tones without reading text aloud", (): void => {
	show([call]);
	expect(screen.getByLabelText("プッシュ信号")).toBeInTheDocument();
	expect(
		screen.queryByLabelText("相手へ読み上げる文章"),
	).not.toBeInTheDocument();
});

test("the lab offers one incoming call without asking how an AI would judge it", (): void => {
	show([]);
	expect(
		screen.getByRole("button", { name: "仮想回線から着信させる" }),
	).toBeInTheDocument();
	expect(screen.queryByLabelText("着信の種類")).not.toBeInTheDocument();
	expect(
		screen.getByText("外部の電話回線と有料APIを使わず、着信を確認できます。"),
	).toBeInTheDocument();
});
