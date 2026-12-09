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
import AppSessionRecord from "./AppSessionRecord.svelte";
import DocumentRecord from "./DocumentRecord.svelte";
import EmailRecord from "./EmailRecord.svelte";
import EventRecord from "./EventRecord.svelte";
import { date, num, str, timeOfDay, weatherCondition, workoutName } from "./format";
import GenericRecord from "./GenericRecord.svelte";
import ListeningRecord from "./ListeningRecord.svelte";
import MessageRecord from "./MessageRecord.svelte";
import OrderRecord from "./OrderRecord.svelte";
import PhotoRecord from "./PhotoRecord.svelte";
import PointRecord from "./PointRecord.svelte";
import PurchaseRecord from "./PurchaseRecord.svelte";
import SampleRecord from "./SampleRecord.svelte";
import SleepRecord from "./SleepRecord.svelte";
import TranscriptRecord from "./TranscriptRecord.svelte";
import VisitRecord from "./VisitRecord.svelte";
import WeatherRecord from "./WeatherRecord.svelte";
import WebVisitRecord from "./WebVisitRecord.svelte";
import WorkoutRecord from "./WorkoutRecord.svelte";

export type RecordViewProps = { record: TypedRecord };

const VIEWS: Record<string, Component<RecordViewProps>> = {
	activity_app_session: AppSessionRecord,
	activity_listening: ListeningRecord,
	activity_web_browsing: WebVisitRecord,
	calendar_event: EventRecord,
	communication_email: EmailRecord,
	communication_message: MessageRecord,
	communication_transcription: TranscriptRecord,
	content_document: DocumentRecord,
	content_photo: PhotoRecord,
	environment_weather: WeatherRecord,
	financial_purchase: OrderRecord,
	financial_transaction: PurchaseRecord,
	health_heart_rate: SampleRecord,
	health_hrv: SampleRecord,
	health_sleep: SleepRecord,
	health_steps: SampleRecord,
	health_wrist_temperature: SampleRecord,
	health_workout: WorkoutRecord,
	location_point: PointRecord,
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
		case "communication_message": {
			const meta = (row.metadata ?? {}) as Record<string, unknown>;
			if (meta.is_from_me === true || meta.is_from_me === "true") return "A message you sent";
			const who = str(row, "from_name") ?? str(row, "from_handle");
			return who ? `A message from ${who}` : null;
		}
		case "health_sleep": {
			const start = date(row, "started_at");
			if (!start) return null;
			// A night that starts after midnight still belongs to the evening before.
			const night = new Date(start.getTime() - (start.getHours() < 6 ? 86400000 : 0));
			return `Sleep, ${night.toLocaleDateString(undefined, { weekday: "long" })} night`;
		}
		case "activity_app_session":
			return str(row, "app_name");
		case "activity_web_browsing":
			return str(row, "page_title") ?? str(row, "domain");
		case "financial_purchase":
			return str(row, "item_name");
		case "content_photo": {
			const kind = str(row, "kind");
			return kind === "video" ? "Video" : kind === "screenshot" ? "Screenshot" : kind === "live_photo" ? "Live photo" : "Photo";
		}
		case "environment_weather":
			return weatherCondition(num(row, "weather_code")) ?? "Weather";
		case "location_point": {
			const at = date(row, "occurred_at");
			return at ? `Where you were at ${timeOfDay(at)}` : null;
		}
		case "health_heart_rate":
			return "Heart rate";
		case "health_hrv":
			return "Heart rate variability";
		case "health_steps":
			return "Steps";
		case "health_wrist_temperature":
			return "Wrist temperature";
		default:
			return null;
	}
}
