# Assurance contracts

## Establish the verdict

Use `mise x -- just check` for the deterministic development gate and `mise x -- just release-check` for the complete local verification sequence.
The release sequence builds the ARM64 lab, bounds its idle footprint before and after browser and SIPp calls, rehearses deployment recovery, and runs the bounded proof, interpreter, fuzz, and mutation campaigns.
`just evidence` checks the source and report identities of retained results.
Changing an implementation, harness, verification recipe, or relevant build input invalidates its receipt.
A retained receipt applies only to its recorded sources.

The manual [hosted workflow](../.github/workflows/software-assurance.yml) runs the same complete inventory across native AMD64 verification and native ARM64 runtime jobs on one commit.
A native test compares the workflow with the `release-check` command and refuses a missing or repeated check.
The runtime job downloads the verification reports and applies the existing evidence gate to their source identities and artifact hashes.
Deployment backups stay on the runtime runner.
The transferred verification reports expire after one day.

The gate requires nonempty expected inventories.
The gate checks proof harness names, browser case names, and Rust fault records using their maintained source records.
Browser results must contain one passed execution per named case, no skipped or flaky case, and no retry.
SIPp must finish one dialog with no failed or remaining call.
Mutation campaigns must have no survivor or timeout.
The mutation report distinguishes compilation errors from killed mutants.
The Rust campaign retains the complete core inventory and adds both verification-image return-value substitutions.
The tests must compile and catch both identity mutants.
The campaign also requires caught result substitutions for verification, ownership restoration, browser preparation, and mutation collection.
A resource limit stop leaves the campaign inconclusive and produces no successful receipt.

Before expensive builds, the hosted workflow executes the Docker source-only target and its corruption controls.
The target also preserves six ARM64 Debian packages whose snapshot downloads failed before runtime verification.
Their SHA256 values come from the signed [snapshot package index](https://snapshot.debian.org/archive/debian/20261105T000000Z/dists/trixie/main/binary-arm64/Packages.xz).
The official Debian package pool supplies the same pinned bytes.
After index refresh, the build stages seed the `apt-get` archive cache with the checked files and preserve the existing version constraints.
The cache filename for `libnspr4-dev` includes its encoded version epoch.
Every preserved package has positive, corrupted, and unchecked controls.

`just package-inputs` checks both pinned image stages through the real [package acquisition plan](https://manpages.debian.org/trixie/apt/apt-get.8.en.html#OPTIONS).
The fixture replays the maintained preparation commands in source order, including index-refresh cleanup hooks.
The acquisition plan runs without network access and must request no repository download for a prefetched package.
Five controls omit archive staging, refresh indexes after staging, or omit the epoch filename.
Each control must restore the affected repository requests.
Checksum controls had validated retrieved bytes without checking which source `apt-get` later selected.
The rejecting controls also challenge the fixture's measurement and input ordering.
The request-bound mutation adapter uses the same executed controls through `just verification package-input-mutations`.

The synthetic microphone fixture disables echo cancellation, noise suppression, and automatic gain control through exact capture constraints.
[Chromium's fake capture documentation](https://chromium.googlesource.com/chromium/src/+/refs/heads/main/media/base/media_switches.cc) warns that audio processing can distort a supplied audio file.
A browser case checks the effective track settings before the echo case measures audio across microphone and hold commands.
The production microphone keeps its normal processing settings.
Browser verification generates fresh audio inputs after refusing non-lab configurations and before inspecting the installation.
A manually generated microphone file had hidden the missing preparation step from local runs.
Process tests exercise absent and stale inputs, and the browser configuration validates the actual audio file before launching Chromium.
Separate process tests require the mutation collector to reject otherwise successful reports that omit either browser preparation or collection.
The collector must identify the missing adapter and leave no successful receipt.
Run the same boundary tests with `mise x -- cargo test --locked -p xtask --features upstream-archives --test upstream_archives`.
The source-only stage preserves the pinned legacy Asterisk and Japanese announcement bytes without compiling either runtime.
Asterisk uses its official release archive because the ordinary download directory retires superseded versions.
The tests fetch the actual archives and independently compare exported file hashes with the Dockerfile's declared digests.
For each archive, a local HTTP fixture must build with valid bytes and fail with a checksum mismatch for corrupt bytes.
Removing only the checksum instruction in the test copy must permit corrupt bytes.
Each instruction and attempt uses distinct content and a distinct digest because Docker may reuse checksum-addressed downloads even with its build cache turned off.
The rejecting control must identify the injected bytes by their actual digest.
Docker's checksum enforcement and SHA256 collision resistance remain external trust assumptions rather than Rust proof claims.

Verification containers use the immutable local ID returned by Docker.
A local image configuration ID doesn't become a registry manifest digest when prefixed with a repository name.
The [Docker image reference contract](https://docs.docker.com/reference/cli/docker/container/run/) permits an image ID.
CLI fault tests keep two distinct engine identities, reject failed inspection and mutable output, and isolate each process's environment.
The native hosted campaign exercises the real engine and refuses registry pulls for verification containers.
Docker image lookup remains outside Kani's Rust semantics.
Reconsider the boundary if image selection introduces policy beyond preserving the validated engine identity.

The runner creates output parents as the caller and restores ownership after container execution without widening private file modes.
A restricted metadata container has no network access and receives fixed generated paths as ownership targets.
CLI faults cover verification, ownership, identity, cleanup, and combined failures.
Cleanup still runs after a verification or ownership failure, and combined errors preserve their causes.
Native report upload and the final evidence check exercise the real file-permission boundary.

## Prove the pure production boundary

The [Kani inventory](../verification/contracts.toml) imports executable production functions from `phone-core`.
It covers call ownership, every call and update action, terminal state refusal, number validation, directory number normalization, shared caller labels, path traversal refusal, routing, retention, playback marks, deadlines, input lengths, and streamed byte budgets.
Enums use their complete generated domains.
Integer properties quantify the declared Rust integer domains, including zero, exact limits, integer extrema, checked overflow, and clock regression where applicable.
The proof target uses 64-bit integer and pointer semantics, matching the intended ARM64 runtime's integer widths.
It doesn't establish equivalence of arbitrary platform libraries or operating systems.

The path proof admits arbitrary byte content and lengths through 257 bytes, with the public parser accepting at most 256 bytes.
The dial-number proof admits arbitrary byte content through 33 bytes.
The national-number proof admits the same domain and checks that only complete Japanese numbers normalize.
The spelling proof quantifies every nine- and ten-digit sequence in its `0` and `+81` forms.
The caller-label proof quantifies up to three matches over three names and doesn't check rendered text.
An independently checked length predicate covers the entire `usize` domain, and an Abstract Syntax Tree (AST) gate binds the public rejection guards to that predicate.
The composition accounts for inputs larger than the finite backing arrays without assuming that every input already fits.
The AST gate also checks the proof inventory, permitted assumptions, public parser wrapper, observation erasure, and loop decrease form.
The path scanner's loop contracts observe an arbitrary byte position while the production caller supplies a fixed observation parameter that can't affect the returned decision.

Kani 0.68.0 runs with loop contracts and an explicit C Bounded Model Checker (CBMC) object-bit configuration.
The positive gate requires the exact expected harness set, successful assertions, and satisfiable coverage checks.
Three negative controls must fail for identified properties rather than for compilation or tool errors.
The first asserts lost ownership after acquiring a line.
The second copies the core and replaces path validation with unconditional acceptance, requiring a loop invariant failure.
The third expands the accepted ASCII alphabet and requires the independent path specification to fail.
The copied implementations stay inside the verification run directory.
The controls preserve the source files under development.

The native verifier checks supported Rust semantics under the recorded harness assumptions.
It doesn't prove the effects of Rusterisk, SQLite, HTTP, file synchronization, cloud inference, or the analog telephone interface.
Those boundaries use the production adapters in native fault tests and real service rehearsals because their external state and operating-system behavior are outside the core proof semantics.
Reconsider the boundary when a deterministic policy or adapter decision fits the executable core without changing its meaning.
Prove that decision before reporting the complete gate as passing.

## Inject failures at observable boundaries

The [fault catalog](../verification/faults.toml) records each covered invariant, the previous gap that hid the defect, and its executable enforcement.
The checker discovers Rust tests in fault files, checks named contract records through the Rust syntax tree, and rejects missing, duplicated, empty, or unresolvable records.
Adding a test alone can't close a cataloged fault without explaining the coverage gap and the prevention mechanism.
The catalog's completeness check applies to its declared Rust test inventory.

Admission tests reject a SQLite insert before a call row exists and observe cleanup of the original external channel.
Readiness tests keep REST responsive while the event stream or reconciliation fails.
An external-media test delays the exact Stasis event, rejects premature bridge attachment, and sends an unrelated channel event first.
The production event consumer updates readiness independently of the serialized controller, so waiting for Stasis can't block delivery of the event needed to continue.
[Asterisk's `applications` resource](https://docs.asterisk.org/Latest_API/API_Documentation/Asterisk_REST_Interface/Applications_REST_API/) supplies the ownership boundary used during reconciliation.

Provider-response tests inject authentication, rate-limit, server, schema, fixed-length overflow, and streamed overflow faults.
A causal barrier stalls one transcription request while another call's recording must become durable through the independent capture worker.
A cancelled download must leave pending metadata, remove its partial file, preserve the gateway copy, and permit a later valid download.
The capture worker must revalidate and replace a corrupt cached file before committing availability or source cleanup.
Successful background work clears only the fault fields it owns and preserves the cause of an unrelated call failure.

Media tests negotiate incorrect codecs, frame sizes, and packet times, overflow the pre-readiness queue, pause output with `MEDIA_XOFF`, resume with `MEDIA_XON`, and deliver audio after cancellation.
The fixtures exchange real WebSocket messages and use causal barriers instead of sleeping until a favorable schedule appears.
Readers for JSON over HTTP and gateway WebSockets enforce transport bounds before field-level parsing.
The tests exercise exact limits and the first rejected byte.
Channel readiness also bounds identifier length and live inventory growth.

Retention tests include more than the history page limit and more than one expiry batch.
They require quota accounting across the complete recording inventory while protecting an active or quarantined owner.
Deletion tests let a worker finish after history deletion and require conditional writes to prevent resurrection.
Notification tests require stable event identities during retries and verify webhook authentication, push encryption, and push signatures.
The ntfy contracts verify Japanese caller notifications, private authentication, bounded acknowledgements, independent channel retries, persistent checkpoints, expiry, and checkpoint removal.
The production eligibility proof quantifies every event, direction, phase, and 64-bit timestamp, including clock regression and the exact 120-second publication bound.
Native string parsing and HTTP fixtures connect those typed inputs to persisted call events.
The proof establishes publication eligibility rather than network delivery or phone receipt.
See the [notification configuration](notifications.md) for payload and installation boundaries.
Actual delivery through a browser vendor's push service remains separate from those cryptographic checks.

## Test the measurement and collection code

Native HTTP fixtures share a bounded reader that consumes the complete declared request before replying or closing a connection.
A header-only recovery fixture caused a Linux connection reset when the body arrived after the headers.
Deterministic reader tests split a complete request at every two-part transport boundary and require the complete body with no unread bytes.
The fixture contract also accepts exactly 4096 bytes and rejects truncated, ambiguous, unsupported, and larger messages.
The fixture results establish the behavior of the shared test helper.

Browser audio checks compare a known signal with a different frequency and an absolute power floor.
The fixtures use a 400 Hz browser microphone, a 500 Hz virtual caller, and 1000 Hz mock read aloud audio.
The browser test checks the saved recording for the corresponding signals after capture completes.
The 730 Hz comparison is a null measurement, not a speech classifier.
Independent unit tests reject silence, an unrelated frequency, and insufficient samples.

The browser microphone fixture carries a continuous tone.
Outgoing Real-time Transport Protocol (RTP) echo must contain that tone before muting, omit the tone across successive sampling windows while muted or held, and contain the tone after resumption.
A fixture with natural silent intervals would weaken the absence measurement.
The waveform regression requires every microphone sample to keep its amplitude throughout the fixture.

The browser inventory also covers settings validation and persistence, number-rule precedence, manual answering, voicemail completion, recording playback and seeking, transcript retry, confirmed deletion, and command refusal.
Tests of server-sent events interrupt browser networking while independent API requests complete and delete calls, then require a fresh convergent history without duplicates.
Session Initiation Protocol (SIP) tests close a proxied live signaling connection, reconnect explicitly, and answer another incoming call.
[Playwright's offline emulation](https://github.com/microsoft/playwright/blob/v1.64.1/docs/src/api/class-browsercontext.md) leaves established WebRTC media unaffected.
Signaling recovery supplies no evidence of RTP recovery after a network outage.

Background recording updates publish through the same committed-event channel as call transitions.
A paused-clock HTTP regression requires updates and deletions before the polling timer can fire and requires failed database commits to publish no event.
Browser lifecycle regressions close offline streams and reject callbacks from retired streams.
Gateway readiness arrives through watched status events even while call history is idle.
A paused-clock HTTP regression toggles maintenance and requires both readiness changes before polling.
The browser validates each status event and clears old readiness after a transport error or an offline event.
Those adapter tests complement the core proofs without proving browser or network behavior for every possible schedule.

Preserved vendor files have Git attributes that turn off text conversion.
A real index and checkout round trip checks byte preservation, while the source inventory binds the attributes to each artifact identity.
The checksum catalog remains authoritative for the preserved original bytes.

A short outgoing call exposed an assumption in the original measurement: a fixed 4096-sample window produced no observation for a valid shorter recording.
The measurement now uses an available window up to 4096 samples, requires at least 800 samples, and retains the same power and null-ratio thresholds.
Unit cases span short and long recordings.
The measurement establishes the presence of the specified fixture signal under its tested conditions.
Speech intelligibility and acoustic quality require their own measurements.

Evidence collectors also have negative tests.
They reject empty or duplicated inventories, stale sources, changed reports, missing browser cases, retries, failed proof assertions, and unreachable proof coverage.
Deployment evidence checks the recorded backup manifest hashes, verifies each backup's current contents, and compares the restored recording hash.
Resealing a changed backup preserves its invalidity for the earlier result.
The evidence contract assumes cooperative control of the checkout and local evidence files.
Adversarial signing requires a separate trust boundary.

## Challenge tests with independent tools

`just miri` runs the core tests under the pinned Miri toolchain with strict provenance.
The interpreter complements the logical harnesses by checking the exercised execution paths for invalid memory behavior.
Passing Miri doesn't extend its tested paths into an all-input proof.
The core forbids unsafe Rust and has no third-party runtime dependencies.

`just fuzz` runs two targets with two fixed seeds each and 10000 executions per seed.
The total campaign is 40000 executions with an input length limit of 512 and AddressSanitizer enabled.
The targets compare path and number parsing with independent specifications and exercise sequences of state and ownership operations.
The campaign copies versioned seed corpora into a private run directory and replays their inputs before mutation.
Successful parser results must preserve their input bytes and round trip through the public parser.
Execution count and seeds determine the campaign's scope.
Elapsed machine time doesn't determine success.
The container deadline is only a resource stop condition.

`just mutants` selects every production Rust file in the core and excludes only the proof harness file.
The gate requires every generated mutant to trigger a test failure or a compilation refusal, with both categories retained in the report.
`just mutants` then runs `just plugin-mutants`, which changes every decision of the archive, notification, and phonebook plugins and runs their native tests.
Both Rust campaigns refuse a report that lacks a caught change in a named source.
The tool leaves macro arguments unchanged, so an `ensure!` condition needs its own accepted and refused cases.
The AI reception plugin and the telephone server have no mutation campaign.
Their native fault tests and the real service rehearsals remain their only challenge.
`just web-mutants` uses Stryker on the frontend's pure timeline reducer and recording duration and capacity conversion functions.
It uses per-test coverage and the pinned TypeScript checker.
The TypeScript mutation result covers those selected functions.
`just console-mutants` independently mutates the console adapter, the settings-workflow core, and its Svelte adapter.
The core tests check 49 ordered edit pairs and 294 changed-value readbacks over selections of at most two values.
The adapter tests check all 1,296 four-action traces for a fixed valid draft and matching readback.
Those finite checks establish their stated bounds without claiming an unbounded TypeScript proof.
The Rust submission guard remains subject to the maintained Kani harnesses.
Installed-instrumenter regressions require Svelte snippet defaults and render arguments to produce mutations at their original positions.
Each instrumented fixture must compile for both client and server rendering.
Both TypeScript collectors reject empty inventories and every status other than killed or compile error, including survivors, timeouts, ignored cases, and runtime errors.
The Kani broken-parser and broken-alphabet controls also challenge macro implementation changes.

## Bound independent NAS recording

The core capacity proof quantifies every 64-bit usage, pending count, recording size, quota, and free-space value.
An independent wide-integer specification checks the four-copy reservation and refuses checked overflow.
Manual retention leaves finished history untouched by elapsed time.
Filesystem statistics, complete bounded directory traversal, and actual recording byte limits connect the pure decision to the runtime.
The proof assumes the external filesystem reports free space accurately and other processes don't consume reserved space after the observation.
Other processes can still consume physical blocks after the check.

The [NAS inventory](../verification/nas.toml) requires fifteen complete native cases.
An encrypted loopback Server Message Block (SMB) server uses synthetic credentials and audio inside a network-isolated ARM64 container.
The server maps an account containing spaces through Samba's documented [username mapping](https://www.samba.org/samba/docs/current/man-html/smb.conf.5.html) and authenticates it with the real client.
Cases cover capture with AI off, unavailable and unwritable storage, separate-session readback, restart, and stable archive identity after restore.
They also cover authenticated overlapping byte ranges, changed and oversize audio, interrupted child cleanup, failed database commit, durable deletion, probe cleanup, and automatic archive retry.
An independently mounted 16 MiB share must return an actual remote disk-full status while the local spool retains its audio.
The production storage-check command also runs with the runtime's unprivileged numeric user and checks valid and invalid credentials containing Unicode and significant whitespace.
The worker case runs the production background loops and observes durable retry state before restoring the SMB service.
The collector rejects missing, duplicated, skipped, retried, unknown, or late cases.

Native database tests preserve unrelated call faults, refuse mismatched archive receipts, prevent publication after deletion, and ignore legacy expiry and local quotas for NAS audio.
The controller releases its store handle before shutdown returns.
Readiness publishes after the controller unpauses background processing.
NAS storage probes use a fixed non-call object identity, verify a synthetic file, and remove the probe without opening a call-service database or listener.

The browser journey checks manual retention, the local quota boundary, keyboard-operated contextual help, narrow layout, enlarged text, and playback retry after a storage failure.
The project combines [200 percent text resizing](https://www.w3.org/WAI/WCAG22/Understanding/resize-text.html) and [text-spacing overrides](https://www.w3.org/WAI/WCAG22/Understanding/text-spacing.html) at a narrow viewport as an assurance target.
Browser storage selection uses a typed status fixture.
The native SMB lab supplies the remote-storage behavior.
Neither fixture establishes a physical handset recording or actual NAS interoperability.
The [recording guide](recordings.md) describes those installation boundaries.

`just security` checks the locked Rust and JavaScript dependencies and scans maintained source for credentials with redacted output.
The gate validates the exact 14-entry source checksum inventory even when a public checkout has no manufacturer originals.
When originals exist, every file must match and the complete archive must be present without symlinks.
Manufacturer originals never enter the maintained source inventory or secret scan, and the scanner has no manufacturer-path exception.
The generated OpenAPI document and TypeScript declarations must match the server schema, and runtime schemas remain tied to those declarations.
These checks reduce identified dependency, schema, and secret risks without claiming a complete security audit.

The recording queue holds one second of audio at 50 frames per second while the storage worker catches up.
The recording test pauses the storage consumer and verifies that the final wave file contains every accepted frame in order.
The browser answers an incoming call after a second tab registers and the first tab disconnects.
The browser gate also runs seven real SIP authentication cases with an isolated Rusterisk instance.
The fixture verifies the installed gateway fingerprint and starts the inspected image by its immutable identifier.
The campaign requires the removal of every fixture container before recording a successful result.
The fixture retains the rendered production endpoints and contexts, substitutes loopback ports, and holds admitted channels in a bounded dialplan wait.
SIPp exercises both gateway registrations, authenticated calls with a telephone number in `From`, wrong credentials, an unknown identity, and a request without authentication.
Independent Asterisk REST Interface (ARI) observations require the exact endpoint, context, and original caller number.
Native counterexamples reject misleading channel names, changed numbers, wrong contexts, and incomplete SIP counters.
The [Rusterisk authentication contract](https://github.com/P4suta/Rusterisk/blob/v0.1.0/docs/inbound-sip-authentication.md) distinguishes the digest identity from the displayed caller number.
The fixture establishes the software contract without assuming the HT813's unobserved caller identity headers.

## Exercise deployment and preserve limits

The public distribution boundary uses the existing validated relative-path type for checksum names.
Filesystem metadata, SHA-256 implementation, and Git archive behavior remain external trust assumptions.
Native tests exercise absent and complete archives, each missing or modified member, duplicate and malformed catalogs, file and directory symlinks, and the real Git archive interface.
Mutation testing for publication covers the changed inventory and archive verification functions.
The telephone-core campaign uses its own source inventory.
The publication checks don't prove publisher permission or whole-filesystem behavior.
Reconsider the boundary if archives need remote acquisition, untrusted manifests, or redistribution permission.

The real deployment rehearsal uses ARM64 app and Rusterisk images, a wrong executable as a failed candidate, an uncommitted recovery journal, and a fresh restored installation.
The rehearsal returns the original installation to service.
The rehearsal sends the `SIGTERM` termination signal to the idle console container and requires exit status zero within two seconds.
It restarts the console and checks installation readiness before continuing.
A missing fixture or failed shutdown prevents a successful receipt.
Native update-port tests inject paired failures, so a failed recovery can't erase the error that triggered it.
Filesystem tests reject symlinks, parent traversal, deep empty directory trees, occupied destinations, and incomplete publication.
Package validation requires the executable, both image archives, licenses, the release's gateway source archive, and the maintained source identity before Docker import.

Recovery must retire the rollback journal and synchronize its parent before sending the HTTP request that reopens call admission.
A real HTTP observer checks the ordering, and a failed retirement must leave quiescence enabled without sending a request.
Standalone backup also refuses a pending journal so it can't bypass interrupted-update recovery.
File and directory synchronization expresses the required persistence order, but actual power-loss behavior still depends on the kernel, filesystem, device controller, and storage medium.

Verification containers have explicit CPU, memory, swap, process, and time limits.
Each run isolates compiler and proof outputs to prevent reuse of stale generated models.
Hardware-free results establish software behavior under the stated service and filesystem assumptions.
The [hardware acceptance procedure](hardware-acceptance.md) remains the boundary for BL3000HM interoperability, HT813 fallback, actual Pi startup, storage power loss, paid AI behavior, and external push delivery.

## Bound the idle footprint

`just footprint started` runs after `just lab` and restarts the lab services, because `just lab` keeps running containers when the images are unchanged.
`just footprint settled` runs after `just browser` and requires the browser evidence for the current sources.
It refuses a service whose main process started after that evidence, so a restart can't replace the post-call state with a fresh process.
The process age comes from `/proc/uptime` and the start time in `/proc/1/stat`, read in the Linux user tick of 100 per second.
Each phase waits `settle_seconds`, samples every service container twice, `window_seconds` apart, and compares the result with [the footprint budgets](../verification/footprint.toml).
Each service records the resident and anonymous memory of its main process, its thread count, and the context switches per minute across its threads.
Each release image records the size that `docker image inspect` reports.
The budgets bound anonymous memory, threads, switches, and image sizes.
Resident memory stays in the report without a budget, because its file-backed pages varied from 12.6 MB to 19.5 MB across two fresh starts of the same app image.
A probe container joins the service's PID namespace and reads `/proc` with the tools of the app build stage, so service images need no shell.
The probe runs as an unprivileged user without network access, capabilities, or a writable root filesystem.
The gate refuses an exceeded budget, a missing or unbudgeted service or image, a malformed process sample, an empty window, and a restarted service.
Rejecting fixtures exceed each budget by one unit, remove each required service, image, and status field, and start a process after the browser evidence.

The switch rate counts the growth of every surviving thread and the full count of every new thread.
A thread that exits during the window loses its final switches, so the rate understates short-lived threads.
A reused thread identity counts from zero.
The window starts when the first sample returns and ends when the second sample starts, so probe startup can shift a reading by about one second.
The first budgets come from runs of the Rusterisk lab with the console on OrbStack ARM64 on 2026-11-24.
They add 25 percent to the highest service value of each phase and 5 percent to each image size, rounded up to the next multiple of 256 KiB, one thread, 50 switches, or 1 MB.
After the browser and SIPp calls, the app's anonymous memory grew from about 4.2 MB to 8.2 MB and its threads from 6 to 14, so the settled budgets record that growth instead of bounding it.
A change that lowers the footprint tightens the matching budget in the same pull request.
Release builds of the app use whole-program link-time optimization, one codegen unit, and size-optimized code.
Those settings cut the stripped `phone-server` and `ht813-console` binaries from 27.1 MB to 15.9 MB, and the app image budget follows the smaller image.
Release builds keep unwinding, so a panicking task stays contained instead of aborting the process.
The lab doesn't establish the footprint on the Raspberry Pi, where Podman, the kernel, and storage differ.

## Verify gateway administration

Two submission harnesses quantify the production guard over every u64 revision, every usize change count, both write modes, and each admitted phase.
They reject revision zero and exhaustion, stale reviews, empty changes, concurrent submissions, and reuse before readback.
The harnesses contain no input assumptions.
They establish guard behavior without modeling native HTTP, firmware scripts, browser lifetimes, or device persistence.

Native adapter contracts cover hidden tokens, exact submitters, form encoding, `disabled` controls, private credentials, source constraints, and read-only refusal.
The reviewed native-script profile binds resource hashes, bounded dynamic literals, dependent control identities, and generated-control positions.
Rejecting fixtures cover missing resources, changed behavior, moved generators, port collisions, stale derived constraints, and conflicting choice aliases.
Offline browser comparison uses private captured firmware pages and exact resources, with every network request intercepted.
The comparison checks all entries and their order for both save and apply on each observed settings page.
Hash equality establishes source identity rather than script semantics, and the Kani guard proof doesn't model the native parser or script-profile translator.
HTTP contracts bind reviews to a browser view and page and require fresh native tokens before one submission.
Readback requires the same parameter identity and control kind.
A secret edit can't conceal an unsuccessful public edit.
Matching public values leave secret changes independently unverified.

The browser fixture exercises navigation caches, pending drafts, console and native authentication expiry, keyboard help, review cancellation, stale preflight, and uncertain results.
It also rejects unapproved inline scripts and styles and verifies cache headers.
Automatic accessibility and narrow-layout checks complement the interaction cases.
Lighthouse checks seven routes in mobile and desktop modes.
The private console's indexing refusal is intentional.
Every other applicable Search Engine Optimization (SEO) audit remains required.

The parameter gate binds all 598 preserved definitions, source lines, and available template assignments.
A separate 597-field inventory binds the four observed settings forms to complete help coverage.
Ten supplemental definitions keep their firmware sources separate from template assignments.
The help schema distinguishes a template line from a device form, and negative fixtures reject empty, duplicated, or misrepresented supplements.
Documentation separates factory claims from template examples and refuses ambiguous numeric definitions.
These checks establish the checked software contracts.
Actual firmware compatibility and analog operation require separate observations.

## Follow ownership across failures

An external channel can exist before the database accepts its call row.
The admission regression injects rejection at that exact commit boundary instead of failing a later operation with a valid row already present.
The controller records the resource before publishing the incoming call and retains a cleanup route that doesn't depend on retrieving the rejected row.
An initial admission failure closes the original channel and disables readiness until reconciliation succeeds.
An offered call also has a five-second deadline, preventing a call with unfinished admission from owning the line indefinitely.
The deadline proof covers every phase and integer boundary.
The adapter test supplies the database failure and observes the channel deletion.

Logical call completion and physical resource release have different lifetimes.
A failed gateway hangup can leave an external channel present after the history row says that the call ended.
The quarantine contract retains ownership during that interval, refuses another owner, and protects the recording from deletion or retention work.
Cleanup retries then release the resource before a later call can own the line.
Tests that checked only the final history phase would miss the remaining gateway resource.
The regression checks ownership and attempted reassignment while deletion is still failing.

Finished-call deletion also competes with background processing.
A worker can download or transcribe audio before a user deletes the history and then attempt its final metadata write afterward.
The deletion contract delays the worker at the relevant boundary and requires the late write to leave the row absent.
Conditional updates bind completion to the still-existing job and call state.
The cleanup queue retains the gateway recording identifier independently of the history row, allowing source deletion after history removal.
The tests exercise those two lifetimes rather than treating absence from the history query as proof that every external copy vanished.

Retention has a similar inventory boundary.
The history endpoint returns a bounded page for display, while quota decisions need the complete durable recording usage.
The large-history fixture places available recordings after more than ten thousand older rows and exceeds one purge batch.
It verifies total usage and file-to-row consistency across successive expiry batches.
The fixture keeps an owned recording outside every purge decision.
The independent retention theorem checks the decision for arbitrary numeric limits, while the database fixture checks that the adapter supplies complete usage and preserves each surviving file.

## Keep readiness evidence specific

A successful channel creation response establishes an identifier before the gateway delivers the corresponding `StasisStart` event.
The earlier gateway fixture returned success for bridge attachment immediately, so the test omitted the ordering constraint of the real server.
The delayed-event fixture now makes premature attachment return a conflict.
An unrelated Stasis event can't release the readiness wait, and disconnect resets the live inventory.
The Rusterisk browser suite supplies a complementary observation of the full event, channel, bridge, and media path.
The native exact-identity contract avoids depending on a favorable scheduler delay to expose the race.

Administrative readiness also needs a narrower meaning than an HTTP server accepting requests.
The candidate gate checks an initialized event consumer and completed gateway reconciliation, including a candidate intentionally paused for an update.
A responsive endpoint of the Asterisk REST Interface (ARI) must fail readiness when its event WebSocket is missing.
Recording workers start paused and remain paused until reconciliation establishes the resource inventory.
A candidate must complete reconciliation before it captures or deletes recordings.
Fault fixtures preserve the responsive REST endpoint while independently breaking each missing prerequisite.

AI status has a different evidence source.
The status field reports whether the provider configuration has credentials, and the interface labels that field as configuration.
The field makes no claim about an established paid provider connection.
The mock lab exercises request framing, audio transfer, tool argument validation, and routing decisions without supplying the provider's actual model behavior.
Provider authentication errors and malformed replies have their own injected tests and error states.
A real account, model response, Japanese speech quality, and network latency remain observations for provider acceptance.

## Preserve restart decisions

The update port models quiescence, backup, stop, candidate startup, health, commit, and recovery.
A rollback journal adds a persistence lifetime beyond those logical phases.
Admission must remain paused while an uncommitted rollback instruction exists.
Otherwise, a later startup can replay an earlier snapshot after new calls have committed.
The common resumption path now removes that instruction and synchronizes its parent before it sends the administrative request to accept calls.
The ordering test observes the filesystem at HTTP receipt, and a conflicting journal directory must prevent the request entirely.
The test covers the adapter boundary omitted by a state-machine test that only recorded a successful recovery followed by resumption.

An interrupted operation also affects the next administrative command.
Standalone backup shared resumption behavior without the pending-journal guard used by replacement.
The guard now runs before configuration reads in backup and also protects installation and replacement.
An operator must complete recovery through `boot` before starting another protected operation.
The regression supplies a pending journal and omits the rest of the installation, requiring the specific recovery refusal before any configuration error.
That arrangement establishes which boundary rejected the operation and prevents an unrelated missing file from making the test appear successful.

Docker image references have an independent restart lifetime.
A source identifier alone can't distinguish two builds that might produce different image contents, and reusing a tag could replace the reference retained for rollback.
Each build has its own identifier alongside the source identity.
The manager fingerprints image configuration and filesystem identity and checks the intended Linux ARM64 target before startup.
A native contract requires different references for different builds of the same source.
Package validation then binds the supplied maintained source tree and required archives to the declared release before importing images.

Paired fault injection examines the error-reporting path during failed recovery.
An original backup or candidate error can coincide with failed resumption, restoration, startup, health, or stop.
Returning only the second error would erase the operation that initiated recovery, while returning only the first would conceal the failed recovery.
The update tests inject both faults in the same run and require the returned error chain to preserve both causes.
The real rehearsal additionally checks service readiness and the sample recording after rejecting a candidate.
Neither an informative error string nor a successful rollback state alone establishes that the restored service can answer another call.

## Optional reception and publication

The optional-reception harness quantifies every call rule and both availability values without input assumptions.
It checks the production routing function: unavailable reception preserves ordinary ringing, and explicit blocking remains effective.
The proof doesn't establish that the host reports actual plugin availability correctly.
Native HTTP observers check automatic-answer refusal, media isolation, preserved recordings, and unavailable ntfy credentials.
The dependency gate rejects plugins that depend on the host or another plugin and checks each host feature combination.
Compiled plugins share process memory, so the routing proof establishes no process-crash isolation.
Real handset behavior and notification receipt require installation observations.

## Headless gateway operations

The headless console client uses the same native validation and source-bound submission guard as browser writes.
Synthetic process tests exercise private files, secret redaction, sealed plans, concurrent claims, stale revisions, ambiguous outcomes, and session cleanup.
Native pseudo-terminal subprocesses exercise automatic human output, explicit JSON, and unstyled output preferences.
Presentation regressions preserve submission exit codes and reject active terminal controls in device text.
A hash-based message authentication code and operating-system file permissions remain cryptographic and kernel assumptions rather than Kani-proved implementations.
CLI readback doesn't establish runtime activation or physical telephone acceptance.

Gateway admission validates the ARI channel ID and canonical creation instant before consuming its generation.
Native controller and SQLite tests cover terminal replay, history deletion, restart, atomic rollback, migration, and valid later generations.
Consumed fingerprints contain no caller or recording data and remain independent of history retention.
Kani checks pure line transitions.
Physical disconnect signaling requires hardware observations.
Schema 2 requires a database snapshot when rolling back to an earlier server.
The [admission decision](adr/consume-gateway-ingress-identities-before-publishing-calls.md) records the boundary.
