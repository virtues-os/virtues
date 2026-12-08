/**
 * Which view draws each record type on the record page (DataView). A type
 * with no view of its own gets GenericRecord, a plain list of its fields.
 *
 * This is separate from `recordKind` in RecordCardBody.svelte: that one sorts
 * citation cards into a few kinds, and its `other` kind covers several of the
 * types that have a view here.
 */

import type { Component } from "svelte";
import type { TypedRecord } from "$lib/api/client";
import EmailRecord from "./EmailRecord.svelte";
import EventRecord from "./EventRecord.svelte";
import { str, workoutName } from "./format";
import GenericRecord from "./GenericRecord.svelte";
import MessageRecord from "./MessageRecord.svelte";
import PurchaseRecord from "./PurchaseRecord.svelte";
import SleepRecord from "./SleepRecord.svelte";
import TranscriptRecord from "./TranscriptRecord.svelte";
import VisitRecord from "./VisitRecord.svelte";
import WorkoutRecord from "./WorkoutRecord.svelte";

export type RecordViewProps = { record: TypedRecord };

const VIEWS: Record<string, Component<RecordViewProps>> = {
	calendar_event: EventRecord,
	communication_email: EmailRecord,
	communication_message: MessageRecord,
	communication_transcription: TranscriptRecord,
	financial_transaction: PurchaseRecord,
	health_sleep: SleepRecord,
	health_workout: WorkoutRecord,
	location_visit: VisitRecord,
};

/** The view for a record type, by table name or record type name. */
export function recordView(name: string): Component<RecordViewProps> {
	return VIEWS[name.replace(/^data_/, "")] ?? GenericRecord;
}

/**
 * A title for a record type whose row has no title column the generic
 * `recordTitle` finds: a workout is named by its activity, a visit by its
 * place. Null leaves the generic title.
 */
export function viewTitle(name: string, row: Record<string, unknown>): string | null {
	switch (name.replace(/^data_/, "")) {
		case "health_workout": {
			const type = str(row, "workout_type");
			return type ? workoutName(type) : null;
		}
		case "location_visit":
			return str(row, "place_name");
		default:
			return null;
	}
}
