//! Resolve the active effect stack and intermediate texture lifetimes on stack changes.
use crate::post::{Input, Pass, Resources};

#[derive(Default)]
pub(super) struct Plan {
    pub steps: Vec<Step>,
    pub scene: bool,
    pub depth: bool,
}

pub(super) struct Step {
    pub order: usize,
    pub index: usize,
    // Output and History now address steps in the whole stack. Source is the raw scene.
    pub inputs: Vec<Input>,
    pub dynamic: bool,
    pub history: bool,
    pub cache: bool,
    pub release: Vec<usize>,
}

#[derive(Clone, Copy, Default)]
struct Usage {
    live: bool,
    history: bool,
}

// The final output and all history writers are independent roots. A writer
// keeps advancing even when the only pass that reads its history is covered.
fn usage(chain: &[Pass], visible: &mut bool) -> Result<Vec<Usage>, String> {
    let mut usage = vec![Usage::default(); chain.len()];
    usage.last_mut().ok_or("empty post chain")?.live = *visible;
    for binding in chain.iter().flat_map(|p| &p.inputs) {
        if let Input::History(i) = binding.input {
            let writer = usage.get_mut(i).ok_or("missing history writer")?;
            writer.live = true;
            writer.history = true;
        }
    }
    *visible = false;
    for (i, pass) in chain.iter().enumerate().rev() {
        if usage[i].live {
            for binding in &pass.inputs {
                match binding.input {
                    Input::Source => *visible = true,
                    Input::Output(j) if j < i => usage[j].live = true,
                    Input::Output(_) => return Err("forward post input".into()),
                    _ => {}
                }
            }
        }
    }
    Ok(usage)
}

impl Plan {
    pub fn build(ids: &[String], library: &Resources, moving: bool) -> Result<Self, String> {
        let mut visible = true;
        let mut chains = Vec::with_capacity(ids.len());
        for id in ids.iter().rev() {
            let chain = library
                .effects
                .get(id)
                .ok_or_else(|| format!("missing post effect {id}"))?;
            chains.push((chain, usage(chain, &mut visible)?));
        }

        let mut plan = Self::default();
        let mut last_use = Vec::new();
        for (order, (chain, usage)) in chains.into_iter().rev().enumerate() {
            let start = plan.steps.len();
            let mut next = start..;
            let indices: Vec<_> = usage
                .iter()
                .map(|u| if u.live { next.next() } else { None })
                .collect();
            let resolve = |i: usize| indices.get(i).copied().flatten().ok_or("missing post pass");
            for (index, (pass, usage)) in chain.iter().zip(usage).enumerate() {
                if !usage.live {
                    continue;
                }
                let mut dynamic = pass.clock;
                let mut inputs = Vec::with_capacity(pass.inputs.len());
                for binding in &pass.inputs {
                    let input = match &binding.input {
                        Input::Source if start > 0 => Input::Output(start - 1),
                        Input::Output(i) => Input::Output(resolve(*i)?),
                        Input::History(i) => Input::History(resolve(*i)?),
                        input => input.clone(),
                    };
                    dynamic |= match input {
                        Input::Source => {
                            plan.scene = true;
                            moving
                        }
                        Input::Depth => {
                            plan.depth = true;
                            moving
                        }
                        Input::Output(i) => {
                            last_use[i] = plan.steps.len();
                            plan.steps[i].dynamic
                        }
                        Input::History(_) => true,
                        Input::Texture(_) => false,
                    };
                    inputs.push(input);
                }
                if dynamic {
                    for input in &inputs {
                        if let Input::Output(i) = *input
                            && !plan.steps[i].dynamic
                        {
                            plan.steps[i].cache = true;
                        }
                    }
                }
                last_use.push(plan.steps.len());
                plan.steps.push(Step {
                    order,
                    index,
                    inputs,
                    dynamic,
                    history: usage.history,
                    cache: !dynamic && (usage.history || index + 1 == chain.len()),
                    release: Vec::new(),
                });
            }
        }
        for (i, last) in last_use.into_iter().enumerate() {
            let step = &plan.steps[i];
            if !step.cache && !step.history && i + 1 < plan.steps.len() {
                plan.steps[last].release.push(i);
            }
        }
        Ok(plan)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::post::Binding;

    fn pass(inputs: impl IntoIterator<Item = Input>) -> Pass {
        Pass {
            name: "pass".into(),
            shader: 0,
            size: None,
            clock: false,
            inputs: inputs
                .into_iter()
                .map(|input| Binding {
                    name: "In".into(),
                    input,
                    linear: false,
                })
                .collect(),
        }
    }

    fn stack(chains: Vec<(&str, Vec<Pass>)>, moving: bool) -> Plan {
        let ids = chains
            .iter()
            .map(|(id, _)| (*id).to_owned())
            .collect::<Vec<_>>();
        let mut library = Resources::default();
        library
            .effects
            .extend(chains.into_iter().map(|(id, chain)| (id.to_owned(), chain)));
        Plan::build(&ids, &library, moving).unwrap()
    }

    #[test]
    fn a_covered_reader_still_keeps_its_writer_and_the_writers_inputs_alive() {
        for moving in [false, true] {
            let plan = stack(
                vec![
                    ("base", vec![pass([Input::Depth])]),
                    (
                        "trail",
                        vec![pass([Input::Source]), pass([Input::History(0)])],
                    ),
                    ("cover", vec![pass([])]),
                ],
                moving,
            );
            assert!(!plan.scene && plan.depth);
            let [base, writer, cover] = plan.steps.as_slice() else {
                panic!("unexpected live passes")
            };
            assert_eq!((writer.order, writer.index), (1, 0));
            assert_eq!(writer.inputs, [Input::Output(0)]);
            assert!(writer.history);
            assert_eq!(writer.dynamic, moving);
            assert_eq!(writer.cache, !moving);
            assert_eq!(base.cache, !moving);
            assert_eq!(writer.release, if moving { vec![0] } else { vec![] });
            assert_eq!((cover.order, cover.index), (2, 0));
            assert!(cover.release.is_empty());
        }
    }

    #[test]
    fn pruning_rebases_forward_history_and_local_outputs_across_effects() {
        let plan = stack(
            vec![
                ("covered", vec![pass([Input::Depth])]),
                (
                    "trail",
                    vec![
                        pass([Input::Source]),
                        pass([Input::History(2)]),
                        pass([Input::Output(1)]),
                    ],
                ),
                ("overlay", vec![pass([Input::Source, Input::History(0)])]),
            ],
            true,
        );
        assert!(!plan.scene && !plan.depth);
        let [read, write, overlay] = plan.steps.as_slice() else {
            panic!("unexpected live passes")
        };
        assert_eq!(read.inputs, [Input::History(1)]);
        assert_eq!(write.inputs, [Input::Output(0)]);
        assert_eq!(overlay.inputs, [Input::Output(1), Input::History(2)]);
        assert!(read.dynamic && write.dynamic && overlay.dynamic);
        assert!(write.history && overlay.history);
        assert_eq!(write.release, [0]);
        assert!(overlay.release.is_empty());
    }

    #[test]
    fn static_inputs_to_clocked_passes_are_cached_and_last_use_releases_temporaries() {
        let animated = Pass {
            clock: true,
            ..pass([Input::Output(1)])
        };
        let plan = stack(
            vec![(
                "filter",
                vec![
                    pass([Input::Source]),
                    pass([Input::Output(0)]),
                    animated,
                    pass([Input::Output(2)]),
                    pass([Input::Output(2), Input::Output(3)]),
                ],
            )],
            false,
        );
        assert!(plan.scene && !plan.depth);
        assert_eq!(plan.steps[1].release, [0]);
        assert!(plan.steps[1].cache);
        assert!(!plan.steps[2].cache);
        assert_eq!(plan.steps[4].release, [2, 3]);
    }

    #[test]
    fn invalid_references_fail_before_any_draws_are_linked() {
        for chain in [
            vec![],
            vec![pass([Input::History(1)])],
            vec![pass([Input::Output(0)])],
        ] {
            let mut library = Resources::default();
            library.effects.insert("invalid".into(), chain);
            assert!(Plan::build(&["invalid".into()], &library, false).is_err());
        }
    }
}
