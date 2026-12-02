//! Sensor channel: driving status and night mode.

use cardroid_protocol::aap;
use cardroid_protocol::ids::*;
use cardroid_protocol::message::Message;

use crate::channels::ch;
use crate::events::{HuEvent, Output};
use crate::headunit::{HeadUnit, decode_error, event, send};

const DRIVING: i32 = aap::SensorType::SensorDrivingStatusData as i32;
const NIGHT: i32 = aap::SensorType::SensorNightMode as i32;

impl HeadUnit {
    pub(crate) fn sensor(&mut self, msg: &Message) -> Vec<Output> {
        match msg.id {
            SENSOR_REQUEST => match msg.decode::<aap::SensorRequest>() {
                Err(e) => vec![decode_error(msg, e)],
                Ok(req) if req.r#type == DRIVING || req.r#type == NIGHT => {
                    self.sensors_requested.insert(req.r#type);
                    let ok = aap::SensorResponse {
                        status: aap::MessageStatus::StatusSuccess as i32,
                    };
                    vec![
                        send(Message::proto(ch::SENSOR, SENSOR_RESPONSE, &ok)),
                        send(self.sensor_batch(req.r#type)),
                    ]
                }
                Ok(_) => {
                    let err = aap::SensorResponse {
                        status: aap::MessageStatus::StatusInvalidSensor as i32,
                    };
                    vec![send(Message::proto(ch::SENSOR, SENSOR_RESPONSE, &err))]
                }
            },
            id => vec![event(HuEvent::Unhandled {
                channel: msg.channel,
                id,
            })],
        }
    }

    pub(crate) fn set_driving(&mut self, driving: bool) -> Vec<Output> {
        self.driving = driving;
        self.push_if_requested(DRIVING)
    }

    pub(crate) fn set_night(&mut self, night: bool) -> Vec<Output> {
        self.night = night;
        self.push_if_requested(NIGHT)
    }

    fn push_if_requested(&self, sensor: i32) -> Vec<Output> {
        if self.sensors_requested.contains(&sensor) {
            vec![send(self.sensor_batch(sensor))]
        } else {
            Vec::new()
        }
    }

    fn sensor_batch(&self, sensor: i32) -> Message {
        let mut batch = aap::SensorBatch::default();
        if sensor == DRIVING {
            let status = if self.driving {
                self.profile.sensors.driving_restricted_status
            } else {
                aap::DrivingStatus::DriveStatusUnrestricted as i32
            };
            batch
                .driving_status_data
                .push(aap::DrivingStatusData { status });
        } else {
            batch.night_mode_data.push(aap::NightModeData {
                night_mode: Some(self.night),
            });
        }
        Message::proto(ch::SENSOR, SENSOR_BATCH, &batch)
    }
}
