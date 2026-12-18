//! The walk downhill: BFGS in Cartesian coordinates with a step cap and backtracking.
//!
//! The walk knows nothing of molecules. It is given a [`Surface`], which says the energy and
//! its gradient at a point, and optionally a [`Guess`] at the inverse Hessian to start from.
//!
//! Without a guess every coordinate is taken to be as stiff as a bond, which makes a floppy
//! molecule creep. The guess is taken afresh every [`Limits::refresh_guess_every`] steps:
//! over a long way what was learned about the stiffness at the start no longer holds, and
//! the model at the new place is the better beginning.
//!
//! Measured on GFN2-xTB from the geometries of the page's editor, without a guess and with
//! the model Hessian of [`crate::model_hessian`]: C32H66 59 steps and 9, cholesterol 348 and
//! about 90, oxytocin (135 atoms) not there after 600 and about 300.

/// The energy at a point, and how it changes around it.
pub struct Point<Found> {
    pub energy: f64,
    /// The gradient of the energy: one number for each coordinate.
    pub gradient: Vec<f64>,
    /// Whatever else the surface found at this point.
    pub found: Found,
}

/// What the walk goes down: an energy that can be computed at any point with its gradient.
pub trait Surface {
    /// What the surface finds at a point besides the energy and the gradient. The walk
    /// keeps it for the point it stands at.
    type Found;

    /// The energy and the gradient at `coordinates`. `Err` with what went wrong: this point
    /// cannot be computed.
    fn evaluate(&mut self, coordinates: &[f64]) -> Result<Point<Self::Found>, String>;
}

/// A guess at the inverse Hessian at a point: a matrix of `n × n` numbers, row by row,
/// for `n` coordinates. It can be handed to another thread (`Send`), so that a walk can be.
pub type Guess = Box<dyn Fn(&[f64]) -> Vec<f64> + Send>;

/// When the walk stops.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Limits {
    /// The walk has arrived when no component of the gradient is larger than this.
    pub largest_gradient: f64,
    /// The walk gives up after this many steps.
    pub max_steps: usize,
    /// The guess at the inverse Hessian is taken afresh after every this many steps.
    pub refresh_guess_every: usize,
}

impl Default for Limits {
    fn default() -> Limits {
        Limits {
            largest_gradient: 2e-5,
            max_steps: 800,
            refresh_guess_every: 40,
        }
    }
}

/// Where a walk is.
#[derive(Clone, Debug, PartialEq)]
pub enum State {
    /// The next step can be taken.
    Going,
    /// The gradient is below the limit: this is a minimum.
    Converged,
    /// The limit of steps was reached before the gradient fell below its limit.
    OutOfSteps,
    /// The walk ran into points that cannot be computed. It stands at the last point that
    /// could.
    Failed(String),
}

/// No coordinate moves further than this in one step.
const LARGEST_MOVE: f64 = 0.3;

/// A step is accepted when the energy did not rise by more than this.
const ENERGY_SLACK: f64 = 1e-10;

/// Each time the energy rises, the step is shortened to this part of itself.
const SHORTENING: f64 = 0.4;

/// A step shortened below this part of the whole is taken as it is.
const SHORTEST_PART: f64 = 1e-4;

/// The least stiffness worth believing in along a step, in energy per length squared.
///
/// Along a flat or downward-curving stretch (a group turning over its barrier) a step teaches
/// nothing about the stiffness, or says it is negative. Left alone, the walk keeps whatever
/// stiffness it assumed there and creeps. Such a step is taken to have met this stiffness:
/// the next one along it is that much longer.
const SOFTEST: f64 = 2e-3;

/// What the diagonal of the inverse Hessian is when there is no guess: every coordinate as
/// stiff as a bond.
const INVERSE_STIFFNESS_OF_A_BOND: f64 = 2.0;

/// A walk downhill on a surface.
pub struct Walk<S: Surface> {
    surface: S,
    guess: Option<Guess>,
    limits: Limits,
    coordinates: Vec<f64>,
    point: Point<S::Found>,
    /// `n × n`, row by row.
    inverse_hessian: Vec<f64>,
    steps: usize,
    state: State,
}

impl<S: Surface> Walk<S> {
    /// Stands at `start` and looks around. `Err` when the starting point itself cannot be
    /// computed: there is nowhere to stand.
    pub fn start(
        mut surface: S,
        start: &[f64],
        limits: Limits,
        guess: Option<Guess>,
    ) -> Result<Walk<S>, String> {
        let coordinates = start.to_vec();
        let point = surface.evaluate(&coordinates)?;
        if !point.energy.is_finite() {
            return Err("the energy at the starting point is not a number".to_string());
        }
        let inverse_hessian = match &guess {
            Some(guess) => guess(&coordinates),
            None => inverse_hessian_of_bonds(coordinates.len()),
        };
        let mut walk = Walk {
            surface,
            guess,
            limits,
            coordinates,
            point,
            inverse_hessian,
            steps: 0,
            state: State::Going,
        };
        walk.state = walk.state_at_this_point();
        Ok(walk)
    }

    pub fn state(&self) -> &State {
        &self.state
    }

    /// Where the walk stands.
    pub fn coordinates(&self) -> &[f64] {
        &self.coordinates
    }

    /// What the surface gave at the point the walk stands at.
    pub fn point(&self) -> &Point<S::Found> {
        &self.point
    }

    /// How many steps were taken.
    pub fn steps(&self) -> usize {
        self.steps
    }

    /// The largest component of the gradient where the walk stands.
    pub fn largest_gradient(&self) -> f64 {
        largest_magnitude(&self.point.gradient)
    }

    pub fn surface(&self) -> &S {
        &self.surface
    }

    /// Whether the walk goes on from the point it stands at.
    fn state_at_this_point(&self) -> State {
        if self.largest_gradient() < self.limits.largest_gradient {
            return State::Converged;
        }
        if self.steps >= self.limits.max_steps {
            return State::OutOfSteps;
        }
        State::Going
    }

    /// Takes one step, if the walk is going. Returns the state after it.
    pub fn step(&mut self) -> &State {
        if self.state != State::Going {
            return &self.state;
        }
        self.refresh_the_guess_if_it_is_time();

        let direction = self.direction();
        let Some((next_coordinates, next_point)) = self.search_along(&direction) else {
            return &self.state;
        };
        self.learn_from_the_step(&next_coordinates, &next_point.gradient);

        self.coordinates = next_coordinates;
        self.point = next_point;
        self.steps += 1;
        self.state = self.state_at_this_point();
        &self.state
    }

    fn refresh_the_guess_if_it_is_time(&mut self) {
        let Some(guess) = &self.guess else {
            return;
        };
        let it_is_time = self.steps > 0 && self.steps % self.limits.refresh_guess_every == 0;
        if it_is_time {
            self.inverse_hessian = guess(&self.coordinates);
        }
    }

    /// The direction of the next step: the Newton step by the inverse Hessian as it is known,
    /// or straight down the gradient if that does not lead down.
    fn direction(&self) -> Vec<f64> {
        let count = self.coordinates.len();
        let gradient = &self.point.gradient;
        let mut direction = vec![0.0; count];
        for row in 0..count {
            let row_of_inverse = &self.inverse_hessian[row * count..(row + 1) * count];
            for column in 0..count {
                direction[row] -= row_of_inverse[column] * gradient[column];
            }
        }
        let leads_down = dot(&direction, gradient) < 0.0;
        if !leads_down {
            direction = gradient.iter().map(|component| -component).collect();
        }
        direction
    }

    /// Goes along `direction` as far as the cap allows, and shortens the step while the
    /// energy rises. Gives the point it accepted. `None`: no point along the direction could
    /// be computed, and the walk has failed.
    fn search_along(&mut self, direction: &[f64]) -> Option<(Vec<f64>, Point<S::Found>)> {
        let energy_here = self.point.energy;
        let mut part = f64::min(1.0, LARGEST_MOVE / largest_magnitude(direction));
        loop {
            let coordinates: Vec<f64> = self
                .coordinates
                .iter()
                .zip(direction)
                .map(|(coordinate, along)| coordinate + part * along)
                .collect();
            let found = self.surface.evaluate(&coordinates);

            let energy = match &found {
                Ok(point) => point.energy,
                Err(_) => f64::INFINITY,
            };
            let accepted = energy <= energy_here + ENERGY_SLACK;
            let cannot_be_shorter = part < SHORTEST_PART;
            if !(accepted || cannot_be_shorter) {
                part *= SHORTENING;
                continue;
            }

            return match found {
                Ok(point) if point.energy.is_finite() => Some((coordinates, point)),
                Ok(_) => {
                    self.state = State::Failed("the energy is not a number".to_string());
                    None
                }
                Err(message) => {
                    self.state = State::Failed(message);
                    None
                }
            };
        }
    }

    /// The BFGS update of the inverse Hessian from the step just taken.
    fn learn_from_the_step(&mut self, next_coordinates: &[f64], next_gradient: &[f64]) {
        let count = self.coordinates.len();
        let step: Vec<f64> = next_coordinates
            .iter()
            .zip(&self.coordinates)
            .map(|(next, here)| next - here)
            .collect();
        let mut change_of_gradient: Vec<f64> = next_gradient
            .iter()
            .zip(&self.point.gradient)
            .map(|(next, here)| next - here)
            .collect();

        // The stiffness met along the step is (step · change of gradient) / (step · step).
        let mut step_dot_change = dot(&step, &change_of_gradient);
        let step_dot_step = dot(&step, &step);
        if step_dot_change < SOFTEST * step_dot_step {
            let missing = (SOFTEST * step_dot_step - step_dot_change) / step_dot_step;
            for coordinate in 0..count {
                change_of_gradient[coordinate] += missing * step[coordinate];
            }
            step_dot_change = SOFTEST * step_dot_step;
        }
        if step_dot_change <= 1e-12 {
            return;
        }

        let inverse = &mut self.inverse_hessian;
        let mut inverse_times_change = vec![0.0; count];
        for row in 0..count {
            for column in 0..count {
                inverse_times_change[row] +=
                    inverse[row * count + column] * change_of_gradient[column];
            }
        }
        let change_dot_inverse_change = dot(&change_of_gradient, &inverse_times_change);
        for row in 0..count {
            for column in 0..count {
                let grows =
                    (step_dot_change + change_dot_inverse_change) * step[row] * step[column]
                        / (step_dot_change * step_dot_change);
                let mixes = (inverse_times_change[row] * step[column]
                    + step[row] * inverse_times_change[column])
                    / step_dot_change;
                inverse[row * count + column] += grows - mixes;
            }
        }
    }
}

fn inverse_hessian_of_bonds(count: usize) -> Vec<f64> {
    let mut inverse = vec![0.0; count * count];
    for coordinate in 0..count {
        inverse[coordinate * count + coordinate] = INVERSE_STIFFNESS_OF_A_BOND;
    }
    inverse
}

fn dot(first: &[f64], second: &[f64]) -> f64 {
    let mut sum = 0.0;
    for (a, b) in first.iter().zip(second) {
        sum += a * b;
    }
    sum
}

fn largest_magnitude(values: &[f64]) -> f64 {
    let mut largest = 0.0;
    for value in values {
        largest = f64::max(largest, value.abs());
    }
    largest
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A bowl: a spring on every coordinate, each of its own stiffness, with its bottom at
    /// the coordinate's number (0, 1, 2, ...).
    struct Bowl {
        stiffness: Vec<f64>,
        evaluations: usize,
    }

    impl Surface for Bowl {
        type Found = ();

        fn evaluate(&mut self, coordinates: &[f64]) -> Result<Point<()>, String> {
            self.evaluations += 1;
            let mut energy = 0.0;
            let mut gradient = Vec::new();
            for (number, coordinate) in coordinates.iter().enumerate() {
                let from_bottom = coordinate - number as f64;
                energy += 0.5 * self.stiffness[number] * from_bottom * from_bottom;
                gradient.push(self.stiffness[number] * from_bottom);
            }
            Ok(Point {
                energy,
                gradient,
                found: (),
            })
        }
    }

    fn bowl() -> Bowl {
        Bowl {
            stiffness: vec![0.5, 0.05, 1.5],
            evaluations: 0,
        }
    }

    #[test]
    fn the_walk_finds_the_bottom_of_a_bowl() {
        let mut walk = Walk::start(bowl(), &[0.4, 0.2, 2.5], Limits::default(), None).unwrap();
        assert_eq!(walk.state(), &State::Going);
        while walk.state() == &State::Going {
            walk.step();
        }
        assert_eq!(walk.state(), &State::Converged);
        for (number, coordinate) in walk.coordinates().iter().enumerate() {
            assert!((coordinate - number as f64).abs() < 1e-3, "{coordinate}");
        }
        assert!(walk.largest_gradient() < Limits::default().largest_gradient);
        assert!(walk.steps() < 30, "{} steps", walk.steps());
    }

    #[test]
    fn a_walk_that_starts_at_the_bottom_has_arrived_without_a_step() {
        let mut walk = Walk::start(bowl(), &[0.0, 1.0, 2.0], Limits::default(), None).unwrap();
        assert_eq!(walk.state(), &State::Converged);
        assert_eq!(walk.step(), &State::Converged);
        assert_eq!(walk.steps(), 0);
        assert_eq!(walk.surface().evaluations, 1);
    }

    #[test]
    fn a_good_guess_takes_the_walk_there_in_one_step() {
        // The inverse of the bowl's own Hessian.
        let exact: Guess = Box::new(|_| {
            let stiffness = [0.5, 0.05, 1.5];
            let mut inverse = vec![0.0; 9];
            for coordinate in 0..3 {
                inverse[coordinate * 3 + coordinate] = 1.0 / stiffness[coordinate];
            }
            inverse
        });
        let start = [0.1, 1.2, 2.1];
        let mut walk = Walk::start(bowl(), &start, Limits::default(), Some(exact)).unwrap();
        assert_eq!(walk.step(), &State::Converged);
        assert_eq!(walk.steps(), 1);
    }

    #[test]
    fn no_coordinate_moves_further_than_the_cap_in_one_step() {
        let far = [30.0, 1.0, 2.0];
        let mut walk = Walk::start(bowl(), &far, Limits::default(), None).unwrap();
        walk.step();
        let moved = (walk.coordinates()[0] - far[0]).abs();
        assert!(moved <= LARGEST_MOVE + 1e-12, "moved {moved}");
    }

    #[test]
    fn the_walk_gives_up_at_its_limit_of_steps() {
        let limits = Limits {
            max_steps: 2,
            ..Limits::default()
        };
        let mut walk = Walk::start(bowl(), &[30.0, 1.0, 2.0], limits, None).unwrap();
        assert_eq!(walk.step(), &State::Going);
        assert_eq!(walk.step(), &State::OutOfSteps);
        assert_eq!(walk.step(), &State::OutOfSteps);
        assert_eq!(walk.steps(), 2);
    }

    /// A bowl with a region around it that cannot be computed.
    struct BowlWithAnEdge {
        bowl: Bowl,
        edge: f64,
    }

    impl Surface for BowlWithAnEdge {
        type Found = ();

        fn evaluate(&mut self, coordinates: &[f64]) -> Result<Point<()>, String> {
            if coordinates[0] < self.edge {
                return Err("beyond the edge".to_string());
            }
            self.bowl.evaluate(coordinates)
        }
    }

    #[test]
    fn a_step_into_what_cannot_be_computed_is_shortened_until_it_can() {
        // The bottom is at 0 and the first step would go 0.3 towards it, past the edge.
        let surface = BowlWithAnEdge {
            bowl: bowl(),
            edge: 0.9,
        };
        let mut walk = Walk::start(surface, &[1.0, 1.0, 2.0], Limits::default(), None).unwrap();
        assert_eq!(walk.step(), &State::Going);
        let first = walk.coordinates()[0];
        assert!((0.9..1.0).contains(&first), "stands at {first}");
    }

    #[test]
    fn a_walk_with_nowhere_to_go_fails_and_stays_where_it_was() {
        struct OnlyTheStart {
            calls: usize,
        }
        impl Surface for OnlyTheStart {
            type Found = ();
            fn evaluate(&mut self, coordinates: &[f64]) -> Result<Point<()>, String> {
                self.calls += 1;
                if self.calls > 1 {
                    return Err("the electrons did not converge".to_string());
                }
                Ok(Point {
                    energy: 1.0,
                    gradient: vec![1.0; coordinates.len()],
                    found: (),
                })
            }
        }
        let surface = OnlyTheStart { calls: 0 };
        let mut walk = Walk::start(surface, &[0.0, 0.0], Limits::default(), None).unwrap();
        let failed = State::Failed("the electrons did not converge".to_string());
        assert_eq!(walk.step(), &failed);
        assert_eq!(walk.coordinates(), [0.0, 0.0]);
        assert_eq!(walk.steps(), 0);
        // And it does not try again by itself.
        let calls = walk.surface().calls;
        assert_eq!(walk.step(), &failed);
        assert_eq!(walk.surface().calls, calls);
    }

    #[test]
    fn a_start_that_cannot_be_computed_is_refused() {
        let surface = BowlWithAnEdge {
            bowl: bowl(),
            edge: 5.0,
        };
        let refused = Walk::start(surface, &[1.0, 1.0, 2.0], Limits::default(), None);
        assert_eq!(refused.err().unwrap(), "beyond the edge");
    }
}
